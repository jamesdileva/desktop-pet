#![windows_subsystem = "windows"]
//! Desktop Pet — single-binary Win32 pet window (architecture §3).
//! The pet itself allocates nothing per frame beyond one small BGRA buffer.

mod animation;
mod avatar;
mod behavior;
mod layouts;
mod pet;
mod scratchpad;
mod storage;
mod win32;

use avatar::{EMBEDDED_PACK_ID, PackInfo};
use pet::{FloorRect, FrameCounts, Pet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Win32::Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, HICON, HTCLIENT, HTTRANSPARENT, IDC_ARROW, IDI_APPLICATION, KillTimer,
    LoadCursorW, LoadIconW, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, RegisterClassW,
    SW_HIDE, SW_SHOW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, ShowWindow,
    TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_CAPTURECHANGED, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE, WM_DROPFILES,
    WM_ENDSESSION, WM_ERASEBKGND, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCCREATE, WM_NCHITTEST, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU, WS_VISIBLE,
};
use windows::core::w;

const ANIM_TIMER: usize = 1;
const POLL_TIMER: usize = 2;
const TELEMETRY_TIMER: usize = 3;
const ANIM_MS: u32 = 100; // 10 FPS
const POLL_MS: u32 = 2000;
const TELEMETRY_MS: u32 = 3000;

/// Posted to the pet window when the foreground window changes (perching).
const PERCH_CALLBACK_MSG: u32 = 0x8002;

/// Pet window handle for the WinEvent callback (set at startup).
static PET_HWND: AtomicUsize = AtomicUsize::new(0);

const MENU_SHOW_HIDE: usize = 1001;
const MENU_PAUSE: usize = 1002;
const MENU_EXIT: usize = 1003;
const MENU_SCRATCHPAD: usize = 1004;
const MENU_AUTOSTART: usize = 1005;
const MENU_PERCH: usize = 1006;
const MENU_PACK_BASE: usize = 2000;
const MENU_LAYOUT_BASE: usize = 3000; // +0 split, +1 center, +2 sidebar, +3 minimize others

const HOTKEY_ID: i32 = 1;
const DEBOUNCE_TIMER: usize = 9001;
const DEBOUNCE_MS: u32 = 500;
const EDIT_ID: usize = 2001;
const CHECK_ID_BASE: usize = 2101; // + row index
const TEXT_ID_BASE: usize = 2201; // + row index
const IDCANCEL_VALUE: usize = 2;
const BM_GETCHECK: u32 = 240;
const BM_SETCHECK: u32 = 241;
const BST_CHECKED_VALUE: usize = 1;

/// In-progress mouse grab of the pet (click vs drag decided by movement).
struct DragState {
    start_x: i32,
    start_y: i32,
    offset_x: i32,
    offset_y: i32,
    moved: bool,
}

/// Live scratchpad window + its controls.
struct ScratchpadState {
    hwnd: HWND,
    edit: HWND,
    checks: [HWND; scratchpad::CHECKLIST_ROWS],
    texts: [HWND; scratchpad::CHECKLIST_ROWS],
}

struct PetApp {
    hwnd: HWND,
    data_dir: PathBuf,
    settings: storage::Settings,
    packs: Vec<PackInfo>,
    current_pack_id: String,
    avatar: avatar::Avatar,
    pet: Pet,
    taskbar: RECT,
    painter: Option<win32::LayeredPainter>,
    current_frame: Vec<u8>,
    tray_icon: HICON,
    user_hidden: bool,
    paused: bool,
    fullscreen: bool,
    anim_timer_on: bool,
    scratchpad: Option<ScratchpadState>,
    /// Foreground window captured when the tray menu opens (the menu
    /// itself would otherwise steal "active window" from layouts).
    active_window: HWND,
    monitors: Vec<FloorRect>,
    load_monitor: behavior::LoadMonitor,
    prev_times: Option<(u64, u64, u64)>,
    perch_hwnd: HWND,
    win_event_hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    draw_x: i32,
    draw_y: i32,
    drag: Option<DragState>,
}

impl PetApp {
    fn counts(&self) -> FrameCounts {
        FrameCounts {
            walk: self.avatar.frame_count("walk"),
            idle: self.avatar.frame_count("idle"),
            interact: self.avatar.frame_count("interact"),
            high_load: self.avatar.frame_count("highLoad"),
            sleep: self.avatar.frame_count("sleep"),
        }
    }

    /// Y of the pet window when standing on the floor (taskbar top / work
    /// area bottom) of the monitor under `x`.
    fn floor_y(&self, x: i32) -> i32 {
        let fw = self.avatar.frame_width() as i32;
        let fh = self.avatar.frame_height() as i32;
        pet::floor_bottom_for_x(&self.monitors, x + fw / 2, self.taskbar.top) - fh
    }

    fn pet_y(&self) -> i32 {
        self.floor_y(self.pet.x())
    }

    fn walk_bounds(&self) -> (i32, i32) {
        let fw = self.avatar.frame_width() as i32;
        if self.monitors.is_empty() {
            (self.taskbar.left, self.taskbar.right - fw)
        } else {
            (
                self.monitors.iter().map(|m| m.left).min().unwrap_or(0),
                self.monitors
                    .iter()
                    .map(|m| m.right)
                    .max()
                    .unwrap_or(self.taskbar.right)
                    - fw,
            )
        }
    }

    /// Where the pet sits on its perch window (top-right of the title
    /// bar, feet overlapping the top edge), if currently perched.
    fn perch_pos(&self) -> Option<(i32, i32)> {
        let target = self.perch_hwnd;
        if target.0.is_null() || !win32::is_window(target) || win32::is_iconic(target) {
            return None;
        }
        let vis = win32::dwm_visible_rect(target)
            .map(|r| (r.right, r.top))
            .unwrap_or_else(|| {
                let r = win32::window_rect(target);
                (r.right, r.top)
            });
        let fw = self.avatar.frame_width() as i32;
        let fh = self.avatar.frame_height() as i32;
        let monitor_top = win32::monitor_rect_for_window(target).top;
        Some(pet::perch_position(vis.0, vis.1, monitor_top, fw, fh))
    }

    fn visible(&self) -> bool {
        !self.user_hidden && !self.fullscreen
    }

    /// Keep window visibility + animation timer consistent with state.
    /// Hibernation kills the animation timer outright (CPU provably 0%).
    fn refresh_visibility(&mut self) {
        let show = self.visible();
        unsafe {
            let _ = ShowWindow(self.hwnd, if show { SW_SHOW } else { SW_HIDE });
        }
        let should_run = show && !self.paused;
        if should_run && !self.anim_timer_on {
            unsafe { SetTimer(Some(self.hwnd), ANIM_TIMER, ANIM_MS, None) };
            self.anim_timer_on = true;
        } else if !should_run && self.anim_timer_on {
            let _ = unsafe { KillTimer(Some(self.hwnd), ANIM_TIMER) };
            self.anim_timer_on = false;
        }
    }

    fn redraw(&mut self) {
        let state = self.pet.state().avatar_name();
        let flip = !self.pet.facing_right();
        let frame_index = self.pet.frame();
        animation::render_frame_into(
            &self.avatar,
            state,
            frame_index,
            flip,
            &mut self.current_frame,
        );
        let w = self.avatar.frame_width() as i32;
        let h = self.avatar.frame_height() as i32;
        let needs_painter = match &self.painter {
            Some(p) => !p.matches(w, h),
            None => true,
        };
        if needs_painter {
            if let Some(mut old) = self.painter.take() {
                old.cleanup();
            }
            match win32::LayeredPainter::new(w, h) {
                Ok(p) => self.painter = Some(p),
                Err(e) => {
                    storage::log_line(
                        &self.data_dir,
                        &format!("LayeredPainter create failed: {e}"),
                    );
                    return;
                }
            }
        }
        let (dx, dy) = self.current_draw_pos();
        self.draw_x = dx;
        self.draw_y = dy;
        if let Some(painter) = &self.painter
            && let Err(e) = painter.draw(self.hwnd, &self.current_frame, dx, dy)
        {
            storage::log_line(&self.data_dir, &format!("UpdateLayeredWindow failed: {e}"));
        }
    }

    /// Where the pet window goes right now: free-drag position while
    /// being dragged, else perch, else standing on its monitor floor.
    fn current_draw_pos(&self) -> (i32, i32) {
        let fw = self.avatar.frame_width() as i32;
        let fh = self.avatar.frame_height() as i32;
        if let Some(d) = &self.drag
            && d.moved
        {
            let cur = win32::cursor_pos();
            return pet::clamp_to_union(
                &self.monitors,
                cur.x - d.offset_x,
                cur.y - d.offset_y,
                fw,
                fh,
            );
        }
        match self.perch_pos() {
            Some(p) => p,
            None => (self.pet.x(), self.pet_y()),
        }
    }

    fn tick(&mut self) {
        // Drop a dead/minimised perch and resume walking from there.
        if !self.perch_hwnd.0.is_null()
            && (!win32::is_window(self.perch_hwnd) || win32::is_iconic(self.perch_hwnd))
        {
            let x = self.draw_x;
            self.perch_hwnd = HWND::default();
            self.pet.set_x(x);
        }
        let counts = self.counts();
        let fps = self.avatar.fps();
        self.pet.step(ANIM_MS, counts, fps);
        self.redraw();
    }

    /// Sample CPU/RAM and the shell busy state; drive Sleep/HighLoad modes.
    fn sample_telemetry(&mut self) {
        let now = win32::system_times();
        let cpu = match (self.prev_times, now) {
            (Some(prev), Some(cur)) => behavior::cpu_percent(prev, cur),
            _ => 0.0,
        };
        self.prev_times = now;
        let mem = win32::memory_load_pct();
        let high = self.load_monitor.update(cpu, mem);
        let mode = behavior::pick_mode(high, win32::is_busy());
        if mode != self.pet.mode() {
            storage::log_line(
                &self.data_dir,
                &format!("telemetry mode -> {mode:?} (cpu {cpu:.0}%, mem {mem:.0}%)"),
            );
            self.pet.set_mode(mode);
            if self.visible() && !self.paused {
                self.redraw();
            }
        }
    }

    fn poll_fullscreen(&mut self) {
        let now = win32::is_d3d_fullscreen();
        if now != self.fullscreen {
            self.fullscreen = now;
            if now && self.scratchpad.is_some() {
                // Never leave the card floating over a fullscreen app.
                self.close_scratchpad();
            }
            self.refresh_visibility();
            if self.visible() && !self.paused {
                self.redraw();
            }
        }
    }

    fn refresh_taskbar(&mut self) {
        if let Some(rect) = win32::taskbar_rect() {
            self.taskbar = rect;
        }
        self.monitors = win32::monitors()
            .iter()
            .map(|m| FloorRect {
                left: m.monitor.left,
                right: m.monitor.right,
                top: m.work.top,
                floor_bottom: m.work.bottom,
            })
            .collect();
        if self.monitors.is_empty() {
            self.monitors.push(FloorRect {
                left: self.taskbar.left,
                right: self.taskbar.right,
                top: self.taskbar.top,
                floor_bottom: self.taskbar.top,
            });
        }
        let (lo, hi) = self.walk_bounds();
        self.pet.set_bounds(lo, hi);
        self.redraw();
    }

    fn on_foreground_changed(&mut self, hwnd: HWND) {
        if !self.settings.perch_enabled {
            return;
        }
        let scratch = self.scratchpad.as_ref().map(|s| s.hwnd);
        if win32::is_perchable(hwnd, self.hwnd, scratch) {
            self.perch_hwnd = hwnd;
            self.redraw();
        }
    }

    fn toggle_perch(&mut self) {
        self.settings.perch_enabled = !self.settings.perch_enabled;
        if !self.settings.perch_enabled {
            let x = self.draw_x;
            self.perch_hwnd = HWND::default();
            self.pet.set_x(x);
        } else if let Some(fg) = {
            let fg = win32::foreground_window();
            (!fg.0.is_null()).then_some(fg)
        } {
            self.on_foreground_changed(fg);
        }
        self.save();
        self.redraw();
    }

    fn toggle_user_hidden(&mut self) {
        self.user_hidden = !self.user_hidden;
        self.refresh_visibility();
        if self.visible() && !self.paused {
            self.redraw();
        }
    }

    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        self.refresh_visibility();
        if self.visible() && !self.paused {
            self.redraw();
        }
    }

    /// Folder packs shown in the tray: those not shadowed by a built-in
    /// pack of the same id (a user's `Avatars\pixel-cat` folder overrides
    /// the built-in cat's art but keeps its menu slot).
    fn visible_file_packs(&self) -> Vec<&PackInfo> {
        self.packs
            .iter()
            .filter(|p| !avatar::is_embedded_id(&p.id))
            .collect()
    }

    fn save(&mut self) {
        // The robot is the default: store None for it (either alias).
        self.settings.avatar = if self.current_pack_id == EMBEDDED_PACK_ID
            || self.current_pack_id == "default-robot"
        {
            None
        } else {
            Some(self.current_pack_id.clone())
        };
        self.settings.x = Some(self.pet.x());
        if let Err(e) = storage::save_settings(&self.data_dir, &self.settings) {
            storage::log_line(&self.data_dir, &format!("save settings failed: {e}"));
        }
    }

    fn switch_pack(&mut self, pack_id: &str) {
        if pack_id == self.current_pack_id {
            return;
        }
        // Folder packs win over built-ins with the same id (user override);
        // otherwise fall through to the embedded catalog.
        let loaded: Result<avatar::Avatar, String> =
            if let Some(info) = self.packs.iter().find(|p| p.id == pack_id) {
                avatar::load_pack(&info.dir)
            } else if avatar::is_embedded_id(pack_id) {
                avatar::load_embedded_by_id(pack_id)
            } else {
                Err(format!("unknown avatar pack {pack_id:?}"))
            };
        match loaded {
            Ok(avatar) => {
                self.apply_avatar(avatar, pack_id.to_string());
            }
            Err(reason) => {
                storage::log_line(
                    &self.data_dir,
                    &format!("avatar pack {pack_id:?} failed ({reason}); using embedded robot"),
                );
                match avatar::load_embedded() {
                    Ok(fallback) => self.apply_avatar(fallback, EMBEDDED_PACK_ID.to_string()),
                    Err(e) => storage::log_line(
                        &self.data_dir,
                        &format!("embedded avatar failed too: {e}"),
                    ),
                }
            }
        }
        self.save();
    }

    fn apply_avatar(&mut self, avatar: avatar::Avatar, pack_id: String) {
        self.avatar = avatar;
        self.current_pack_id = pack_id;
        let w = self.avatar.frame_width() as i32;
        let h = self.avatar.frame_height() as i32;
        let (lo, hi) = self.walk_bounds();
        self.pet.set_bounds(lo, hi);
        if let Err(e) = win32::move_window(self.hwnd, self.pet.x(), self.pet_y(), w, h) {
            storage::log_line(&self.data_dir, &format!("resize pet window failed: {e}"));
        }
        self.redraw();
    }

    // --- Scratchpad (Sprint 2) ---

    /// Read all controls and write scratchpad.md + checklist.json.
    fn persist_scratchpad(&self) {
        let Some(s) = &self.scratchpad else { return };
        let text = win32::get_window_text(s.edit);
        if let Err(e) = storage::save_scratchpad_text(&self.data_dir, &text) {
            storage::log_line(&self.data_dir, &format!("save scratchpad failed: {e}"));
        }
        let rows: Vec<(String, bool)> = s
            .texts
            .iter()
            .zip(s.checks.iter())
            .map(|(t, c)| {
                let done = win32::send_message(*c, BM_GETCHECK, 0, 0) == BST_CHECKED_VALUE as isize;
                (win32::get_window_text(*t), done)
            })
            .collect();
        let items = scratchpad::collect_items(&rows);
        if let Err(e) = storage::save_checklist(&self.data_dir, &items) {
            storage::log_line(&self.data_dir, &format!("save checklist failed: {e}"));
        }
    }

    /// Save and destroy the scratchpad window (it must not merely hide:
    /// a hidden window still costs resources — Sprint 2 acceptance).
    fn close_scratchpad(&mut self) {
        if self.scratchpad.is_none() {
            return;
        }
        self.persist_scratchpad();
        if let Some(s) = self.scratchpad.take() {
            let _ = unsafe { DestroyWindow(s.hwnd) };
        }
    }

    fn toggle_scratchpad(&mut self) {
        if self.scratchpad.is_some() {
            self.close_scratchpad();
        } else if !self.fullscreen {
            self.open_scratchpad();
        }
    }

    fn open_scratchpad(&mut self) {
        const CARD_W: i32 = 280;
        // Outer height; client area is ~40px shorter (caption + borders),
        // so 364 leaves room for all 5 checklist rows (last ends ~310 client).
        const CARD_H: i32 = 364;
        let work = win32::work_area_for_window(self.hwnd);
        let x = self
            .draw_x
            .clamp(work.left, (work.right - CARD_W).max(work.left));
        let mut y = self.draw_y - CARD_H - 6;
        if y < work.top {
            y = work.top;
        }
        if y + CARD_H > work.bottom {
            y = (work.bottom - CARD_H).max(work.top);
        }
        let instance: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap_or_default().into() };
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE;
        let hwnd = match win32::create_window(
            WS_EX_TOOLWINDOW,
            w!("DesktopPetScratchpad"),
            w!("Scratchpad"),
            style,
            x,
            y,
            CARD_W,
            CARD_H,
            None,
            0,
            Some(instance),
            Some(self as *const PetApp as *const std::ffi::c_void),
        ) {
            Ok(h) => h,
            Err(e) => {
                storage::log_line(&self.data_dir, &format!("create scratchpad failed: {e}"));
                return;
            }
        };
        // EDIT: multiline, auto-scroll, tab moves focus (no ES_WANTRETURN trap).
        let edit_style =
            WINDOW_STYLE(0x50000000 | 0x00200000 | 0x00800000 | 0x0004 | 0x0040 | 0x0100); // CHILD|VISIBLE|VSCROLL|BORDER|ES_MULTILINE|ES_AUTOVSCROLL|ES_NOHIDESEL
        let edit = win32::create_window(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            w!(""),
            edit_style,
            8,
            8,
            CARD_W - 16,
            168,
            Some(hwnd),
            EDIT_ID,
            Some(instance),
            None,
        )
        .unwrap_or_default();
        let mut checks = [HWND::default(); scratchpad::CHECKLIST_ROWS];
        let mut texts = [HWND::default(); scratchpad::CHECKLIST_ROWS];
        for i in 0..scratchpad::CHECKLIST_ROWS {
            let row_y = 186 + (i as i32) * 26;
            let check_style = WINDOW_STYLE(0x50000000 | 0x00000003); // CHILD|VISIBLE|BS_AUTOCHECKBOX
            checks[i] = win32::create_window(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!(""),
                check_style,
                8,
                row_y,
                20,
                20,
                Some(hwnd),
                CHECK_ID_BASE + i,
                Some(instance),
                None,
            )
            .unwrap_or_default();
            let text_style = WINDOW_STYLE(0x50000000 | 0x00800000 | 0x0100); // CHILD|VISIBLE|BORDER|NOHIDESEL
            texts[i] = win32::create_window(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                text_style,
                32,
                row_y,
                CARD_W - 40,
                20,
                Some(hwnd),
                TEXT_ID_BASE + i,
                Some(instance),
                None,
            )
            .unwrap_or_default();
        }
        self.scratchpad = Some(ScratchpadState {
            hwnd,
            edit,
            checks,
            texts,
        });
        // Load persisted content.
        let _ = win32::set_window_text(edit, &storage::load_scratchpad_text(&self.data_dir));
        let items = storage::load_checklist(&self.data_dir);
        for (i, (text, done)) in scratchpad::row_values(&items).into_iter().enumerate() {
            let _ = win32::set_window_text(texts[i], &text);
            win32::send_message(
                checks[i],
                BM_SETCHECK,
                if done { BST_CHECKED_VALUE } else { 0 },
                0,
            );
        }
        // Hotkey/tray invocation comes from a background process; without
        // this the card can open unfocused and swallow no keystrokes.
        win32::set_foreground(hwnd);
        win32::set_focus(edit);
    }

    /// Refresh the EDIT contents from disk (e.g. after a file drop).
    fn reload_scratchpad_text(&self) {
        if let Some(s) = &self.scratchpad {
            let _ = win32::set_window_text(s.edit, &storage::load_scratchpad_text(&self.data_dir));
        }
    }

    fn toggle_autostart(&mut self) {
        let desired = !self.settings.start_with_windows;
        let result = if desired {
            win32::set_autostart(&win32::exe_path())
        } else {
            win32::remove_autostart()
        };
        match result {
            Ok(()) => {
                self.settings.start_with_windows = desired;
                self.save();
            }
            Err(e) => storage::log_line(
                &self.data_dir,
                &format!("toggle start-with-Windows failed: {e}"),
            ),
        }
    }

    /// Right-click tray menu: visibility, pause, avatar packs, exit.
    fn show_tray_menu(&mut self) {
        // Capture the active window before our own SetForegroundWindow
        // below makes the pet the menu owner (layouts need it).
        let fg = win32::foreground_window();
        let scratch_hwnd = self.scratchpad.as_ref().map(|s| s.hwnd);
        if !fg.0.is_null() && fg != self.hwnd && Some(fg) != scratch_hwnd {
            self.active_window = fg;
        }
        let show_label = if self.user_hidden {
            "Show pet"
        } else {
            "Hide pet"
        };
        let scratch_label = if self.scratchpad.is_some() {
            "Close scratchpad"
        } else {
            "Scratchpad"
        };
        let mut wide = win32::WideStrings::new();
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let _ = AppendMenuW(menu, MF_STRING, MENU_SHOW_HIDE, wide.get(show_label));
            let pause_label = if self.paused { "Resume" } else { "Pause" };
            let _ = AppendMenuW(menu, MF_STRING, MENU_PAUSE, wide.get(pause_label));
            let _ = AppendMenuW(menu, MF_STRING, MENU_SCRATCHPAD, wide.get(scratch_label));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, wide.get(""));

            // Avatar submenu: built-ins first (embedded in the exe), then
            // user folder packs (same-id folders shadow the built-in art).
            if let Ok(sub) = CreatePopupMenu() {
                let mut idx = 0usize;
                for (id, name) in avatar::embedded_display_names() {
                    let selected = self.current_pack_id == id
                        || (id == "default-robot" && self.current_pack_id == EMBEDDED_PACK_ID);
                    let label = format!("{} {name} (built-in)", if selected { "• " } else { "" });
                    let _ = AppendMenuW(sub, MF_STRING, MENU_PACK_BASE + idx, wide.get(&label));
                    idx += 1;
                }
                for pack in self.visible_file_packs() {
                    let label = format!(
                        "{} {}",
                        if pack.id == self.current_pack_id {
                            "• "
                        } else {
                            ""
                        },
                        pack.display_name
                    );
                    let _ = AppendMenuW(sub, MF_STRING, MENU_PACK_BASE + idx, wide.get(&label));
                    idx += 1;
                }
                let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, wide.get("Avatar"));
            }
            // Layout submenu.
            if let Ok(sub) = CreatePopupMenu() {
                for (i, label) in [
                    "Split 50/50",
                    "Center 70%",
                    "Main + Sidebar 70/30",
                    "Minimize Others",
                ]
                .iter()
                .enumerate()
                {
                    let _ = AppendMenuW(sub, MF_STRING, MENU_LAYOUT_BASE + i, wide.get(label));
                }
                let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, wide.get("Layout"));
            }
            let autostart_label = format!(
                "{} Start with Windows",
                if self.settings.start_with_windows {
                    "• "
                } else {
                    ""
                }
            );
            let _ = AppendMenuW(menu, MF_STRING, MENU_AUTOSTART, wide.get(&autostart_label));
            let perch_label = format!(
                "{} Perch on active window",
                if self.settings.perch_enabled {
                    "• "
                } else {
                    ""
                }
            );
            let _ = AppendMenuW(menu, MF_STRING, MENU_PERCH, wide.get(&perch_label));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, wide.get(""));
            let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Exit"));

            let pt = win32::cursor_pos();
            let _ = SetForegroundWindow(self.hwnd);
            let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, None, self.hwnd, None);
            let _ = PostMessageW(Some(self.hwnd), 0, WPARAM(0), LPARAM(0)); // WM_NULL finishes menu tracking
            let _ = DestroyMenu(menu);
        }
    }

    fn handle_command(&mut self, id: usize) {
        match id {
            MENU_SHOW_HIDE => self.toggle_user_hidden(),
            MENU_PAUSE => self.toggle_pause(),
            MENU_SCRATCHPAD => self.toggle_scratchpad(),
            MENU_AUTOSTART => self.toggle_autostart(),
            MENU_PERCH => self.toggle_perch(),
            MENU_LAYOUT_BASE => layouts::apply(
                layouts::LayoutKind::Split50,
                self.hwnd,
                self.scratchpad.as_ref().map(|s| s.hwnd),
                self.active_window,
                &self.data_dir,
            ),
            _ if id == MENU_LAYOUT_BASE + 1 => layouts::apply(
                layouts::LayoutKind::Center70,
                self.hwnd,
                self.scratchpad.as_ref().map(|s| s.hwnd),
                self.active_window,
                &self.data_dir,
            ),
            _ if id == MENU_LAYOUT_BASE + 2 => layouts::apply(
                layouts::LayoutKind::MainSidebar7030,
                self.hwnd,
                self.scratchpad.as_ref().map(|s| s.hwnd),
                self.active_window,
                &self.data_dir,
            ),
            _ if id == MENU_LAYOUT_BASE + 3 => layouts::apply(
                layouts::LayoutKind::MinimizeOthers,
                self.hwnd,
                self.scratchpad.as_ref().map(|s| s.hwnd),
                self.active_window,
                &self.data_dir,
            ),
            MENU_EXIT => {
                self.save();
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            n if (MENU_PACK_BASE..MENU_PACK_BASE + avatar::EMBEDDED_IDS.len()).contains(&n) => {
                let id = avatar::EMBEDDED_IDS[n - MENU_PACK_BASE];
                self.switch_pack(id);
            }
            n if n >= MENU_PACK_BASE + avatar::EMBEDDED_IDS.len() => {
                let visible = self.visible_file_packs();
                let idx = n - MENU_PACK_BASE - avatar::EMBEDDED_IDS.len();
                if let Some(pack) = visible.get(idx) {
                    let id = pack.id.clone();
                    self.switch_pack(&id);
                }
            }
            _ => {}
        }
    }
}

/// Scratchpad card proc. Userdata is the same `PetApp` pointer as the pet.
unsafe extern "system" fn scratch_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = lparam.0 as *const CREATESTRUCTW;
            if !cs.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if ptr == 0 {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let app = &mut *(ptr as *mut PetApp);
        match msg {
            WM_COMMAND => {
                let id = wparam.0 & 0xffff;
                let notify = (wparam.0 >> 16) & 0xffff;
                if id == IDCANCEL_VALUE {
                    app.close_scratchpad(); // Esc via IsDialogMessage
                } else if notify == 768 {
                    // EN_CHANGE: debounce persistence.
                    SetTimer(Some(hwnd), DEBOUNCE_TIMER, DEBOUNCE_MS, None);
                } else if notify == 0 && (CHECK_ID_BASE..CHECK_ID_BASE + 5).contains(&id) {
                    // BN_CLICKED on a checklist checkbox: save now.
                    app.persist_scratchpad();
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == DEBOUNCE_TIMER {
                    let _ = KillTimer(Some(hwnd), DEBOUNCE_TIMER);
                    app.persist_scratchpad();
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_CLOSE => {
                app.close_scratchpad();
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_DESTROY => windows::Win32::Foundation::LRESULT(0),
            WM_ERASEBKGND => windows::Win32::Foundation::LRESULT(1),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// WinEvent foreground callback (runs on the pet's UI thread via the
/// out-of-context hook's message delivery). Posts the new foreground
/// window to the pet window; all state changes happen in the wndproc.
unsafe extern "system" fn foreground_hook_proc(
    _hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_thread: u32,
    _event_time: u32,
) {
    if event != 3 {
        // EVENT_SYSTEM_FOREGROUND
        return;
    }
    let pet = PET_HWND.load(Ordering::SeqCst);
    if pet != 0 {
        let _ = unsafe {
            PostMessageW(
                Some(HWND(pet as *mut std::ffi::c_void)),
                PERCH_CALLBACK_MSG,
                WPARAM(hwnd.0 as usize),
                LPARAM(0),
            )
        };
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = lparam.0 as *const CREATESTRUCTW;
            if !cs.is_null() {
                let ptr = (*cs).lpCreateParams as isize;
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if ptr == 0 {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let app = &mut *(ptr as *mut PetApp);
        match msg {
            WM_TIMER => {
                match wparam.0 {
                    x if x == ANIM_TIMER => app.tick(),
                    x if x == POLL_TIMER => app.poll_fullscreen(),
                    x if x == TELEMETRY_TIMER => app.sample_telemetry(),
                    _ => {}
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_NCHITTEST => {
                let sx = ((lparam.0 as u32) & 0xffff) as u16 as i16 as i32;
                let sy = (((lparam.0 as u32) >> 16) & 0xffff) as u16 as i16 as i32;
                let lx = sx - app.draw_x;
                let ly = sy - app.draw_y;
                let fw = app.avatar.frame_width() as i32;
                let fh = app.avatar.frame_height() as i32;
                let alpha = if lx >= 0 && ly >= 0 && lx < fw && ly < fh {
                    animation::frame_alpha(&app.current_frame, app.avatar.frame_width(), lx, ly)
                } else {
                    0
                };
                if alpha > 0 {
                    windows::Win32::Foundation::LRESULT(HTCLIENT as isize)
                } else {
                    windows::Win32::Foundation::LRESULT(HTTRANSPARENT as isize)
                }
            }
            WM_LBUTTONDOWN => {
                // Begin a potential drag; the up-button decides click vs drag.
                let cur = win32::cursor_pos();
                app.drag = Some(DragState {
                    start_x: cur.x,
                    start_y: cur.y,
                    offset_x: cur.x - app.draw_x,
                    offset_y: cur.y - app.draw_y,
                    moved: false,
                });
                SetCapture(hwnd);
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let mut dragging = false;
                if let Some(d) = &mut app.drag {
                    let cur = win32::cursor_pos();
                    if !d.moved && pet::drag_exceeds_threshold(d.start_x, d.start_y, cur.x, cur.y) {
                        d.moved = true;
                        app.pet.interact();
                    }
                    dragging = d.moved;
                }
                if dragging {
                    app.redraw();
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_LBUTTONUP => {
                if let Some(d) = app.drag.take() {
                    let _ = ReleaseCapture();
                    if d.moved {
                        // Drop: leave any perch, resume on the floor below.
                        let cur = win32::cursor_pos();
                        let fw = app.avatar.frame_width() as i32;
                        let fh = app.avatar.frame_height() as i32;
                        let (dx, _) = pet::clamp_to_union(
                            &app.monitors,
                            cur.x - d.offset_x,
                            cur.y - d.offset_y,
                            fw,
                            fh,
                        );
                        app.perch_hwnd = HWND::default();
                        app.pet.set_x(dx);
                        app.redraw();
                    } else {
                        // Plain click: interact + toggle scratchpad.
                        app.pet.interact();
                        app.redraw();
                        app.toggle_scratchpad();
                    }
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                app.drag = None;
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_HOTKEY => {
                if wparam.0 as i32 == HOTKEY_ID {
                    app.toggle_scratchpad();
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_DROPFILES => {
                let paths = win32::drop_paths_and_finish(lparam.0);
                if !paths.is_empty() {
                    if let Err(e) = scratchpad::append_drop_paths(&app.data_dir, &paths) {
                        storage::log_line(
                            &app.data_dir,
                            &format!("append dropped paths failed: {e}"),
                        );
                    }
                    app.pet.interact();
                    app.redraw();
                    app.reload_scratchpad_text();
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_COMMAND => {
                let id = wparam.0 & 0xffff;
                app.handle_command(id);
                windows::Win32::Foundation::LRESULT(0)
            }
            PERCH_CALLBACK_MSG => {
                let target = HWND(wparam.0 as *mut std::ffi::c_void);
                app.on_foreground_changed(target);
                windows::Win32::Foundation::LRESULT(0)
            }
            win32::TRAY_CALLBACK_MSG => {
                match lparam.0 as u32 {
                    WM_RBUTTONUP => app.show_tray_menu(),
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => app.toggle_user_hidden(),
                    _ => {}
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
                app.refresh_taskbar();
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_ENDSESSION => {
                if wparam.0 != 0 {
                    app.save();
                    let _ = DestroyWindow(hwnd);
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_ERASEBKGND => windows::Win32::Foundation::LRESULT(1),
            WM_DESTROY => {
                app.close_scratchpad();
                win32::unregister_hotkey(hwnd, HOTKEY_ID);
                win32::unhook_foreground_hook(app.win_event_hook);
                let _ = KillTimer(Some(hwnd), ANIM_TIMER);
                let _ = KillTimer(Some(hwnd), POLL_TIMER);
                let _ = KillTimer(Some(hwnd), TELEMETRY_TIMER);
                app.anim_timer_on = false;
                if let Some(mut painter) = app.painter.take() {
                    painter.cleanup();
                }
                win32::tray_remove(hwnd);
                app.save();
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
                windows::Win32::Foundation::LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Resolve the initially selected avatar; any failure falls back to embedded.
fn load_initial_avatar(
    settings_avatar: Option<&str>,
    packs: &[PackInfo],
    data_dir: &Path,
) -> (avatar::Avatar, String) {
    let wanted = settings_avatar.unwrap_or(EMBEDDED_PACK_ID);
    // Folder pack wins over a built-in with the same id (user override).
    if let Some(info) = packs.iter().find(|p| p.id == wanted) {
        match avatar::load_pack(&info.dir) {
            Ok(avatar) => return (avatar, wanted.to_string()),
            Err(reason) => storage::log_line(
                data_dir,
                &format!("saved avatar pack {wanted:?} failed ({reason}); using embedded robot"),
            ),
        }
    } else if avatar::is_embedded_id(wanted) {
        match avatar::load_embedded_by_id(wanted) {
            Ok(avatar) => return (avatar, wanted.to_string()),
            Err(reason) => storage::log_line(
                data_dir,
                &format!("embedded avatar {wanted:?} failed ({reason}); using embedded robot"),
            ),
        }
    } else {
        storage::log_line(
            data_dir,
            &format!("saved avatar pack {wanted:?} not found; using embedded robot"),
        );
    }
    match avatar::load_embedded() {
        Ok(avatar) => (avatar, EMBEDDED_PACK_ID.to_string()),
        Err(e) => {
            // Embedded data is compiled in and covered by tests; if this ever
            // fails there is nothing sensible to show.
            storage::log_line(data_dir, &format!("embedded avatar failed: {e}"));
            std::process::exit(1);
        }
    }
}

fn fallback_shape() -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}

fn run() -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // Single-instance guard (named mutex, session scope).
        let mutex = match CreateMutexW(None, false, w!("Local\\DesktopPetSingleInstance")) {
            Ok(h) => h,
            Err(_) => return 1,
        };
        if GetLastError() == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
            return 0;
        }
        let _mutex_guard = mutex; // held for program lifetime

        let data_dir = storage::data_dir();
        let exe_dir = win32::exe_dir();
        let settings = storage::load_settings(&data_dir);
        if settings.start_with_windows {
            // Best-effort repair if the exe moved since opt-in (ADR-0002).
            if let Err(e) = win32::set_autostart(&win32::exe_path()) {
                storage::log_line(&data_dir, &format!("autostart repair failed: {e}"));
            }
        }
        let packs = avatar::discover_packs(&[exe_dir, data_dir.clone()]);
        let (avatar, current_pack_id) =
            load_initial_avatar(settings.avatar.as_deref(), &packs, &data_dir);

        let taskbar = win32::taskbar_rect().unwrap_or_else(fallback_shape);
        let fw = avatar.frame_width() as i32;
        let fh = avatar.frame_height() as i32;
        let mut monitors: Vec<FloorRect> = win32::monitors()
            .iter()
            .map(|m| FloorRect {
                left: m.monitor.left,
                right: m.monitor.right,
                top: m.work.top,
                floor_bottom: m.work.bottom,
            })
            .collect();
        if monitors.is_empty() {
            monitors.push(FloorRect {
                left: taskbar.left,
                right: taskbar.right,
                top: taskbar.top,
                floor_bottom: taskbar.top,
            });
        }
        let min_x = monitors
            .iter()
            .map(|m| m.left)
            .min()
            .unwrap_or(taskbar.left);
        let max_x = monitors
            .iter()
            .map(|m| m.right)
            .max()
            .unwrap_or(taskbar.right)
            - fw;
        let start_x = settings
            .x
            .unwrap_or((taskbar.left + taskbar.right) / 2 - fw / 2)
            .clamp(min_x, max_x.max(min_x));
        let start_y = pet::floor_bottom_for_x(&monitors, start_x + fw / 2, taskbar.top) - fh;
        let pet = Pet::new(start_x, min_x, max_x);

        // Tray icon from the first idle frame, falling back to a stock icon.
        let first_frame = animation::render_frame(&avatar, "idle", 0, false);
        let tray_icon = win32::icon_from_bgra(&first_frame, fw, fh)
            .unwrap_or_else(|| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());

        let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        // Exe icon resource (id 1, from desktop-pet.ico via build.rs).
        let app_icon = LoadIconW(
            Some(hinstance),
            windows::core::PCWSTR(std::ptr::without_provenance_mut(1)),
        )
        .unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: app_icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH::default(),
            lpszMenuName: windows::core::PCWSTR::null(),
            lpszClassName: w!("DesktopPetWindow"),
        };
        if RegisterClassW(&wc) == 0 {
            storage::log_line(&data_dir, "RegisterClassW failed");
            return 1;
        }
        let scratch_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(scratch_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: app_icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: windows::Win32::Graphics::Gdi::GetSysColorBrush(
                windows::Win32::Graphics::Gdi::COLOR_WINDOW,
            ),
            lpszMenuName: windows::core::PCWSTR::null(),
            lpszClassName: w!("DesktopPetScratchpad"),
        };
        if RegisterClassW(&scratch_class) == 0 {
            storage::log_line(&data_dir, "RegisterClassW(Scratchpad) failed");
            return 1;
        }

        let app = Box::new(PetApp {
            hwnd: HWND::default(),
            data_dir: data_dir.clone(),
            settings,
            packs,
            current_pack_id,
            avatar,
            pet,
            taskbar,
            painter: None,
            current_frame: first_frame,
            tray_icon,
            user_hidden: false,
            paused: false,
            fullscreen: false,
            anim_timer_on: false,
            scratchpad: None,
            active_window: HWND::default(),
            monitors,
            load_monitor: behavior::LoadMonitor::new(),
            prev_times: None,
            perch_hwnd: HWND::default(),
            win_event_hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK::default(),
            draw_x: start_x,
            draw_y: start_y,
            drag: None,
        });
        let app_ptr = Box::into_raw(app);
        let hwnd = match CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("DesktopPetWindow"),
            w!("Desktop Pet"),
            WS_POPUP,
            start_x,
            start_y,
            fw,
            fh,
            None,
            None,
            Some(hinstance),
            Some(app_ptr as *const std::ffi::c_void),
        ) {
            Ok(h) => h,
            Err(e) => {
                storage::log_line(&data_dir, &format!("CreateWindowExW failed: {e}"));
                return 1;
            }
        };
        (*app_ptr).hwnd = hwnd;

        // First paint + show (SW_SHOWNA via ShowWindow through refresh would
        // activate; use SW_SHOWNA constant directly).
        let app_ref = &mut *app_ptr;
        app_ref.redraw();
        let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNA);
        if !win32::tray_add(hwnd, app_ref.tray_icon) {
            storage::log_line(&data_dir, "Shell_NotifyIconW(NIM_ADD) failed");
        }
        app_ref.refresh_visibility();
        PET_HWND.store(hwnd.0 as usize, Ordering::SeqCst);
        app_ref.win_event_hook = win32::install_foreground_hook(Some(foreground_hook_proc));
        if app_ref.win_event_hook.is_invalid() {
            storage::log_line(
                &data_dir,
                "SetWinEventHook(foreground) failed; perching unavailable",
            );
        }
        app_ref.on_foreground_changed(win32::foreground_window());
        SetTimer(Some(hwnd), POLL_TIMER, POLL_MS, None);
        SetTimer(Some(hwnd), TELEMETRY_TIMER, TELEMETRY_MS, None);
        win32::drag_accept_files(hwnd);
        if let Err(e) = win32::register_scratchpad_hotkey(hwnd, HOTKEY_ID) {
            storage::log_line(
                &data_dir,
                &format!("RegisterHotKey(Ctrl+Alt+Space) failed (in use?): {e}"),
            );
        }

        let mut msg: MSG = std::mem::zeroed();
        loop {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 == 0 || r.0 == -1 {
                break;
            }
            // Dialog-style keys (Esc/Tab) go to the scratchpad when open.
            let scratch_hwnd = (*app_ptr).scratchpad.as_ref().map(|s| s.hwnd);
            if let Some(sh) = scratch_hwnd
                && win32::is_dialog_message(sh, &msg)
            {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        msg.wParam.0 as i32
    }
}

fn main() {
    std::process::exit(run());
}

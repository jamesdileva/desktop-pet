#![windows_subsystem = "windows"]
//! Desktop Pet — single-binary Win32 pet window (architecture §3).
//! The pet itself allocates nothing per frame beyond one small BGRA buffer.

mod animation;
mod avatar;
mod pet;
mod storage;
mod win32;

use avatar::{EMBEDDED_PACK_ID, PackInfo};
use pet::{FrameCounts, Pet};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, HICON, HTCLIENT, HTTRANSPARENT, IDC_ARROW, IDI_APPLICATION, KillTimer,
    LoadCursorW, LoadIconW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, RegisterClassW, SW_HIDE,
    SW_SHOW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, ShowWindow, TPM_RIGHTBUTTON,
    TrackPopupMenu, TranslateMessage, WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE, WM_ENDSESSION,
    WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCCREATE, WM_NCHITTEST,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

const ANIM_TIMER: usize = 1;
const POLL_TIMER: usize = 2;
const ANIM_MS: u32 = 100; // 10 FPS
const POLL_MS: u32 = 2000;

const MENU_SHOW_HIDE: usize = 1001;
const MENU_PAUSE: usize = 1002;
const MENU_EXIT: usize = 1003;
const MENU_PACK_BASE: usize = 2000;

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
}

impl PetApp {
    fn counts(&self) -> FrameCounts {
        FrameCounts {
            walk: self.avatar.frame_count("walk"),
            idle: self.avatar.frame_count("idle"),
            interact: self.avatar.frame_count("interact"),
        }
    }

    fn pet_y(&self) -> i32 {
        self.taskbar.bottom - self.avatar.frame_height() as i32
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
        if let Some(painter) = &self.painter
            && let Err(e) = painter.draw(self.hwnd, &self.current_frame, self.pet.x(), self.pet_y())
        {
            storage::log_line(&self.data_dir, &format!("UpdateLayeredWindow failed: {e}"));
        }
    }

    fn tick(&mut self) {
        let counts = self.counts();
        let fps = self.avatar.fps();
        self.pet.step(ANIM_MS, counts, fps);
        self.redraw();
    }

    fn poll_fullscreen(&mut self) {
        let now = win32::is_fullscreen_or_busy();
        if now != self.fullscreen {
            self.fullscreen = now;
            self.refresh_visibility();
            if self.visible() && !self.paused {
                self.redraw();
            }
        }
    }

    fn refresh_taskbar(&mut self) {
        if let Some(rect) = win32::taskbar_rect() {
            self.taskbar = rect;
            let w = self.avatar.frame_width() as i32;
            self.pet.set_bounds(rect.left, rect.right - w);
        }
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

    fn save(&mut self) {
        self.settings.avatar = if self.current_pack_id == EMBEDDED_PACK_ID {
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
        let loaded: Result<avatar::Avatar, String> = if pack_id == EMBEDDED_PACK_ID {
            avatar::load_embedded()
        } else if let Some(info) = self.packs.iter().find(|p| p.id == pack_id) {
            avatar::load_pack(&info.dir)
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
        self.pet
            .set_bounds(self.taskbar.left, self.taskbar.right - w);
        if let Err(e) = win32::move_window(self.hwnd, self.pet.x(), self.pet_y(), w, h) {
            storage::log_line(&self.data_dir, &format!("resize pet window failed: {e}"));
        }
        self.redraw();
    }

    /// Right-click tray menu: visibility, pause, avatar packs, exit.
    fn show_tray_menu(&mut self) {
        let show_label = if self.user_hidden {
            "Show pet"
        } else {
            "Hide pet"
        };
        let mut wide = win32::WideStrings::new();
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let _ = AppendMenuW(menu, MF_STRING, MENU_SHOW_HIDE, wide.get(show_label));
            let pause_label = if self.paused { "Resume" } else { "Pause" };
            let _ = AppendMenuW(menu, MF_STRING, MENU_PAUSE, wide.get(pause_label));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, wide.get(""));

            // Avatar submenu.
            if let Ok(sub) = CreatePopupMenu() {
                let mut idx = 0usize;
                let embedded_label = format!(
                    "{} {}",
                    if self.current_pack_id == EMBEDDED_PACK_ID {
                        "• "
                    } else {
                        ""
                    },
                    self.avatar.manifest.name
                );
                let _ = AppendMenuW(
                    sub,
                    MF_STRING,
                    MENU_PACK_BASE + idx,
                    wide.get(&format!("{embedded_label} (built-in)")),
                );
                idx += 1;
                for pack in &self.packs {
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
                let _ = AppendMenuW(
                    menu,
                    windows::Win32::UI::WindowsAndMessaging::MF_POPUP,
                    sub.0 as usize,
                    wide.get("Avatar"),
                );
            }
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
            MENU_EXIT => {
                self.save();
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            MENU_PACK_BASE => self.switch_pack(EMBEDDED_PACK_ID),
            n if n > MENU_PACK_BASE => {
                let idx = n - MENU_PACK_BASE - 1;
                if let Some(pack) = self.packs.get(idx) {
                    let id = pack.id.clone();
                    self.switch_pack(&id);
                }
            }
            _ => {}
        }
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
                    _ => {}
                }
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_NCHITTEST => {
                let sx = ((lparam.0 as u32) & 0xffff) as u16 as i16 as i32;
                let sy = (((lparam.0 as u32) >> 16) & 0xffff) as u16 as i16 as i32;
                let lx = sx - app.pet.x();
                let ly = sy - app.pet_y();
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
                app.pet.interact();
                app.redraw();
                windows::Win32::Foundation::LRESULT(0)
            }
            WM_COMMAND => {
                let id = wparam.0 & 0xffff;
                app.handle_command(id);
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
                let _ = KillTimer(Some(hwnd), ANIM_TIMER);
                let _ = KillTimer(Some(hwnd), POLL_TIMER);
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
    if wanted != EMBEDDED_PACK_ID {
        if let Some(info) = packs.iter().find(|p| p.id == wanted) {
            match avatar::load_pack(&info.dir) {
                Ok(avatar) => return (avatar, wanted.to_string()),
                Err(reason) => storage::log_line(
                    data_dir,
                    &format!(
                        "saved avatar pack {wanted:?} failed ({reason}); using embedded robot"
                    ),
                ),
            }
        } else {
            storage::log_line(
                data_dir,
                &format!("saved avatar pack {wanted:?} not found; using embedded robot"),
            );
        }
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
        let packs = avatar::discover_packs(&[exe_dir, data_dir.clone()]);
        let (avatar, current_pack_id) =
            load_initial_avatar(settings.avatar.as_deref(), &packs, &data_dir);

        let taskbar = win32::taskbar_rect().unwrap_or_else(fallback_shape);
        let fw = avatar.frame_width() as i32;
        let fh = avatar.frame_height() as i32;
        let min_x = taskbar.left;
        let max_x = taskbar.right - fw;
        let start_x = settings
            .x
            .unwrap_or((taskbar.left + taskbar.right) / 2 - fw / 2)
            .clamp(min_x, max_x.max(min_x));
        let start_y = taskbar.bottom - fh;
        let pet = Pet::new(start_x, min_x, max_x);

        // Tray icon from the first idle frame, falling back to a stock icon.
        let first_frame = animation::render_frame(&avatar, "idle", 0, false);
        let tray_icon = win32::icon_from_bgra(&first_frame, fw, fh)
            .unwrap_or_else(|| LoadIconW(None, IDI_APPLICATION).unwrap_or_default());

        let hinstance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: HICON::default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH::default(),
            lpszMenuName: windows::core::PCWSTR::null(),
            lpszClassName: w!("DesktopPetWindow"),
        };
        if RegisterClassW(&wc) == 0 {
            storage::log_line(&data_dir, "RegisterClassW failed");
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
        SetTimer(Some(hwnd), POLL_TIMER, POLL_MS, None);

        let mut msg: MSG = std::mem::zeroed();
        loop {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 == 0 || r.0 == -1 {
                break;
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

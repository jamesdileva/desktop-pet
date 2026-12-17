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
use pet::{FloorRect, FrameCounts, Pet, PetState};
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
    WS_CAPTION, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    WS_SYSMENU, WS_VISIBLE,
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
const MENU_FREEROAM: usize = 1007;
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

/// Gravity fall after a drag-drop onto empty space (Sprint 5): the pet
/// drops from the release point to its monitor floor.
struct FallingState {
    x: i32,
    y: f64,
    vy: f64,
}

/// Dog+cat visit phases (Sprint 5/5.1): the cat visits rarely — chase,
/// snuggle face-to-face, one of them gets up and runs off, then the cat
/// leaves and disappears until the next visit.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EncounterPhase {
    Chase,
    Snuggle,
    DepartDog,
    DepartCat,
    CatExit,
}

struct Encounter {
    phase: EncounterPhase,
    elapsed_ms: u32,
    count: u32,
    flee_right: bool,
    catch_streak: u32,
    dog_base: i32,
    cat_base: i32,
}

/// Delay before the first cat visit after the dog is selected.
const FIRST_VISIT_MS: u32 = 6_000;

/// Companion cat draw size: deliberately smaller than the dog's 48px
/// sprite (owner request — kitty is the little one).
const COMPANION_W: usize = 34;
const COMPANION_H: usize = 34;

/// Move a pet toward `target` at `speed` px/s for one tick; true if arrived.
fn move_toward(p: &mut Pet, target: i32, speed: f64) -> bool {
    let dx = target - p.x();
    if dx == 0 {
        return true;
    }
    p.set_facing_right(dx > 0);
    let step = speed * (ANIM_MS as f64 / 1000.0);
    if (dx as f64).abs() <= step {
        p.set_x(target);
        true
    } else {
        p.set_x(p.x() + (step.round() as i32) * dx.signum());
        false
    }
}

fn counts_for_avatar(a: &avatar::Avatar) -> FrameCounts {
    FrameCounts {
        walk: a.frame_count("walk"),
        idle: a.frame_count("idle"),
        interact: a.frame_count("interact"),
        high_load: a.frame_count("highLoad"),
        sleep: a.frame_count("sleep"),
    }
}

/// In-progress mouse grab of the pet (click vs drag decided by movement).
struct DragState {
    start_x: i32,
    start_y: i32,
    offset_x: i32,
    offset_y: i32,
    moved: bool,
}

/// Companion cat that runs ahead of the dog avatar (Sprint 5): its own
/// tiny layered window with an independent walk cycle.
struct CompanionState {
    hwnd: HWND,
    painter: Option<win32::LayeredPainter>,
    frame: Vec<u8>,
    pet: Pet,
    avatar: avatar::Avatar,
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
    perch_last_left: Option<i32>,
    falling: Option<FallingState>,
    companion: Option<CompanionState>,
    exiting: bool,
    encounter: Option<Encounter>,
    roam_ms: u32,
    encounters_done: u32,
    win_event_hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    draw_x: i32,
    draw_y: i32,
    drag: Option<DragState>,
}

/// Ensure a layered painter exists for the given frame size.
fn ensure_painter(
    slot: &mut Option<win32::LayeredPainter>,
    w: i32,
    h: i32,
    data_dir: &Path,
) -> bool {
    let needs = match slot {
        Some(p) => !p.matches(w, h),
        None => true,
    };
    if needs {
        if let Some(mut old) = slot.take() {
            old.cleanup();
        }
        match win32::LayeredPainter::new(w, h) {
            Ok(p) => *slot = Some(p),
            Err(e) => {
                storage::log_line(data_dir, &format!("LayeredPainter create failed: {e}"));
                return false;
            }
        }
    }
    true
}

/// Dance flourish offset: (extra flip, hop pixels) for the dance state.
fn dance_offset(p: &Pet) -> (bool, i32) {
    if p.state() != PetState::Dance {
        return (false, 0);
    }
    let progress = (p.state_elapsed_ms() as f64 / pet::DANCE_MS as f64).min(1.0);
    let hop = ((progress * std::f64::consts::PI * 3.0).sin().abs() * 7.0).round() as i32;
    (progress > 0.5, hop)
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

    fn is_dog(&self) -> bool {
        self.current_pack_id == "dog"
    }

    /// Create the companion cat window if the dog is the active avatar.
    /// Create the companion cat window at a spawn X (visit start).
    fn create_companion_at(&mut self, spawn_x: i32, flee_right: bool) {
        if self.companion.is_some() {
            return;
        }
        let cat_avatar = match avatar::load_embedded_by_id("pixel-cat") {
            Ok(a) => a,
            Err(e) => {
                storage::log_line(
                    &self.data_dir,
                    &format!("companion cat failed to load: {e}"),
                );
                return;
            }
        };
        let fw = COMPANION_W as i32;
        let fh = COMPANION_H as i32;
        let (lo, hi) = self.pet.bounds();
        let start_x = spawn_x.clamp(lo, hi.max(lo));
        let mut cat = Pet::new(start_x, lo, hi);
        cat.set_speed(58.0);
        cat.set_facing_right(flee_right);
        let instance: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap_or_default().into() };
        let cy = self.current_draw_pos().1;
        let hwnd = match win32::create_window(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
            w!("DesktopPetCompanion"),
            w!("Desktop Pet Companion"),
            WS_POPUP,
            spawn_x,
            cy,
            fw,
            fh,
            None,
            0,
            Some(instance),
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                storage::log_line(&self.data_dir, &format!("create companion failed: {e}"));
                return;
            }
        };
        self.companion = Some(CompanionState {
            hwnd,
            painter: None,
            frame: Vec::new(),
            pet: cat,
            avatar: cat_avatar,
        });
        self.refresh_visibility();
        self.companion_redraw();
    }

    fn destroy_companion(&mut self) {
        self.encounter = None;
        self.roam_ms = FIRST_VISIT_MS;
        if let Some(mut c) = self.companion.take() {
            if let Some(mut p) = c.painter.take() {
                p.cleanup();
            }
            let _ = unsafe { DestroyWindow(c.hwnd) };
        }
    }

    /// Advance + paint the companion cat (called from the pet tick).
    fn companion_tick(&mut self) {
        let Some(c) = &mut self.companion else { return };
        let (lo, hi) = self.pet.bounds();
        c.pet.set_bounds(lo, hi);
        let counts = counts_for_avatar(&c.avatar);
        c.pet.step(ANIM_MS, counts, c.avatar.fps());
        self.companion_redraw();
    }

    fn companion_redraw(&mut self) {
        // Phase 1: render the frame (mutable companion only).
        let (hwnd, pet_x, fw, fh, hop);
        {
            let Some(c) = &mut self.companion else { return };
            fw = COMPANION_W as i32;
            fh = COMPANION_H as i32;
            if !ensure_painter(&mut c.painter, fw, fh, &self.data_dir) {
                return;
            }
            let mut flip = !c.pet.facing_right();
            let (dance_flip, hop_px) = dance_offset(&c.pet);
            if dance_flip {
                flip = !flip;
            }
            hop = hop_px;
            hwnd = c.hwnd;
            pet_x = c.pet.x();
            animation::render_frame_scaled(
                &c.avatar,
                c.pet.state().avatar_name(),
                c.pet.frame(),
                flip,
                COMPANION_W,
                COMPANION_H,
                &mut c.frame,
            );
        }
        // Phase 2: position from the pet's perch/floor context. On a
        // perch, align the cat's feet with the dog's feet baseline.
        let dog_fh = self.avatar.frame_height() as i32;
        let dy = match self.perch_y() {
            Some(y) => y + dog_fh - fh,
            None => {
                let bottom =
                    pet::floor_bottom_for_x(&self.monitors, pet_x + fw / 2, self.taskbar.top);
                bottom - fh
            }
        } - hop;
        // Phase 3: paint.
        if !win32::is_window(hwnd) {
            return;
        }
        if let Some(c) = &self.companion
            && let Some(painter) = &c.painter
            && let Err(e) = painter.draw(hwnd, &c.frame, pet_x, dy)
        {
            storage::log_line(&self.data_dir, &format!("companion draw failed: {e}"));
        }
    }

    /// Delay until the next cat visit after one ends (rare, varies).
    fn next_visit_interval(&self) -> u32 {
        45_000 + (self.encounters_done * 37 % 35) * 1000
    }

    /// Begin a cat visit: spawn the cat at the span edge ahead of the
    /// dog (in its facing direction) and start the chase.
    fn start_visit(&mut self) {
        let (lo, hi) = self.pet.bounds();
        if hi - lo < 220 {
            self.roam_ms = 15_000; // span too narrow to play in; retry later
            return;
        }
        let flee_right = self.pet.facing_right();
        let cat_w = COMPANION_W as i32;
        let spawn_x = if flee_right { hi - cat_w } else { lo };
        self.create_companion_at(spawn_x, flee_right);
        if self.companion.is_none() {
            self.roam_ms = 15_000;
            return;
        }
        self.encounter = Some(Encounter {
            phase: EncounterPhase::Chase,
            elapsed_ms: 0,
            count: self.encounters_done,
            flee_right,
            catch_streak: 0,
            dog_base: 0,
            cat_base: 0,
        });
        self.pet.force_state(PetState::Walk);
    }

    /// One tick of visit choreography: chase -> snuggle -> depart -> cat exits.
    fn encounter_tick(&mut self) {
        let Some(mut enc) = self.encounter.take() else {
            return;
        };
        enc.elapsed_ms += ANIM_MS;
        let dog_counts = counts_for_avatar(&self.avatar);
        let dog_fps = self.avatar.fps();
        // Keep the cat on the same surface span as the dog.
        let (lo, hi) = self.pet.bounds();
        if let Some(c) = &mut self.companion {
            c.pet.set_bounds(lo, hi);
        }
        let advance_both = |app: &mut PetApp| {
            app.pet.advance_animation(ANIM_MS, dog_counts, dog_fps);
            if let Some(c) = &mut app.companion {
                let cc = counts_for_avatar(&c.avatar);
                let cf = c.avatar.fps();
                c.pet.advance_animation(ANIM_MS, cc, cf);
            }
        };
        match enc.phase {
            EncounterPhase::Chase => {
                // Cat flees away from the dog; its flee direction only
                // flips near the span edge (hysteresis prevents the
                // left/right tweaking oscillation at the boundary).
                let cat_x = self.companion.as_ref().map(|c| c.pet.x()).unwrap_or(0);
                if enc.flee_right && cat_x >= hi - 24 {
                    enc.flee_right = false;
                } else if !enc.flee_right && cat_x <= lo + 24 {
                    enc.flee_right = true;
                }
                let cat_target = if enc.flee_right { hi } else { lo };
                let cat_facing_right;
                if let Some(c) = &mut self.companion {
                    move_toward(&mut c.pet, cat_target, 58.0);
                    cat_facing_right = c.pet.facing_right();
                } else {
                    cat_facing_right = enc.flee_right;
                }
                // Dog pursues, aiming just behind the cat.
                let cat_now = self.companion.as_ref().map(|c| c.pet.x()).unwrap_or(cat_x);
                let dog_w = self.avatar.frame_width() as i32;
                let dog_target = if cat_facing_right {
                    cat_now - dog_w - 6
                } else {
                    cat_now + COMPANION_W as i32 + 6
                }
                .clamp(lo, hi);
                move_toward(&mut self.pet, dog_target, 54.0);
                advance_both(self);
                // Catch check: edge-to-edge gap behind the cat.
                let gap = if cat_facing_right {
                    cat_now - (self.pet.x() + dog_w)
                } else {
                    self.pet.x() - (cat_now + COMPANION_W as i32)
                };
                if gap <= 8 {
                    enc.catch_streak += 1;
                } else {
                    enc.catch_streak = 0;
                }
                if enc.catch_streak >= 3 || enc.elapsed_ms >= 12000 {
                    enc.phase = EncounterPhase::Snuggle;
                    enc.elapsed_ms = 0;
                    enc.dog_base = self.pet.x();
                    enc.cat_base = cat_now;
                    self.pet.force_state(PetState::Interact);
                    if let Some(c) = &mut self.companion {
                        c.pet.force_state(PetState::Interact);
                    }
                    // Face each other by relative position — never butt-to-butt.
                    if self.pet.x() < cat_now {
                        self.pet.set_facing_right(true);
                        if let Some(c) = &mut self.companion {
                            c.pet.set_facing_right(false);
                        }
                    } else {
                        self.pet.set_facing_right(false);
                        if let Some(c) = &mut self.companion {
                            c.pet.set_facing_right(true);
                        }
                    }
                }
            }
            EncounterPhase::Snuggle => {
                let sway = ((enc.elapsed_ms as f64 / 300.0).sin() * 2.0).round() as i32;
                self.pet.set_x(enc.dog_base + sway);
                if let Some(c) = &mut self.companion {
                    c.pet.set_x(enc.cat_base - sway);
                }
                advance_both(self);
                if enc.elapsed_ms >= 4000 {
                    enc.elapsed_ms = 0;
                    if enc.count % 2 == 0 {
                        enc.phase = EncounterPhase::DepartDog;
                        self.pet.force_state(PetState::Walk);
                        if let Some(c) = &mut self.companion {
                            c.pet.force_state(PetState::Idle);
                            c.pet.set_facing_right(self.pet.facing_right());
                        }
                    } else {
                        enc.phase = EncounterPhase::DepartCat;
                        self.pet.force_state(PetState::Idle);
                        if let Some(c) = &mut self.companion {
                            c.pet.force_state(PetState::Walk);
                            self.pet.set_facing_right(c.pet.facing_right());
                        }
                    }
                }
            }
            EncounterPhase::DepartDog => {
                let (lo, hi) = self.pet.bounds();
                let edge = if self.pet.facing_right() { hi } else { lo };
                let arrived = move_toward(&mut self.pet, edge, 80.0);
                advance_both(self);
                if arrived || enc.elapsed_ms >= 5000 {
                    // Dog ran off; now the cat leaves too (visit over).
                    enc.phase = EncounterPhase::CatExit;
                    enc.elapsed_ms = 0;
                    self.pet.force_state(PetState::Walk);
                    if let Some(c) = &mut self.companion {
                        c.pet.force_state(PetState::Walk);
                    }
                }
            }
            EncounterPhase::DepartCat => {
                let (lo, hi) = self.pet.bounds();
                let (edge, arrived) = match &mut self.companion {
                    Some(c) => {
                        let e = if c.pet.facing_right() { hi } else { lo };
                        (e, move_toward(&mut c.pet, e, 92.0))
                    }
                    None => (lo, true),
                };
                let _ = edge;
                advance_both(self);
                if arrived || enc.elapsed_ms >= 5000 {
                    // Cat ran off the edge: visit over, cat despawns.
                    self.encounters_done += 1;
                    let next = self.next_visit_interval();
                    self.destroy_companion();
                    self.roam_ms = next;
                    self.pet.force_state(PetState::Walk);
                    return;
                }
            }
            EncounterPhase::CatExit => {
                // Cat runs to its nearest edge and disappears; the dog
                // resumes normal roaming meanwhile.
                let (lo, hi) = self.pet.bounds();
                let cat_x = self.companion.as_ref().map(|c| c.pet.x()).unwrap_or(0);
                let edge = if cat_x - lo < hi - cat_x { lo } else { hi };
                let arrived = match &mut self.companion {
                    Some(c) => move_toward(&mut c.pet, edge, 92.0),
                    None => true,
                };
                let counts = self.counts();
                let fps = self.avatar.fps();
                self.pet.step(ANIM_MS, counts, fps);
                if let Some(c) = &mut self.companion {
                    let cc = counts_for_avatar(&c.avatar);
                    let cf = c.avatar.fps();
                    c.pet.advance_animation(ANIM_MS, cc, cf);
                }
                self.companion_redraw();
                if arrived || enc.elapsed_ms >= 4000 {
                    self.encounters_done += 1;
                    let next = self.next_visit_interval();
                    self.destroy_companion();
                    self.roam_ms = next;
                    return;
                }
            }
        }
        self.encounter = Some(enc);
        self.companion_redraw();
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
    /// Walkable span along the perch window's top edge: from its left
    /// edge to just left of the caption buttons. None when the window
    /// is gone/minimised or too narrow to perch on.
    fn perch_span(&self, target: HWND) -> Option<(i32, i32, RECT)> {
        if target.0.is_null() || !win32::is_window(target) || win32::is_iconic(target) {
            return None;
        }
        let vis = win32::dwm_visible_rect(target).unwrap_or_else(|| win32::window_rect(target));
        let fw = self.avatar.frame_width() as i32;
        let lo = vis.left + 2;
        let hi = vis.right - pet::CAPTION_BUTTONS_RESERVE - fw;
        if hi < lo {
            return None;
        }
        Some((lo, hi, vis))
    }

    /// Y of the perch (top edge, clamped on-screen).
    fn perch_y(&self) -> Option<i32> {
        let target = self.perch_hwnd;
        let (_, _, vis) = self.perch_span(target)?;
        let fw = self.avatar.frame_width() as i32;
        let fh = self.avatar.frame_height() as i32;
        let monitor_top = win32::monitor_rect_for_window(target).top;
        Some(pet::perch_position(vis.right, vis.top, monitor_top, fw, fh).1)
    }

    /// Keep the pet's walk bounds synced to the perch window's top span,
    /// shifting the pet by the window's movement (drag following).
    fn sync_perch_bounds(&mut self) {
        let Some((lo, hi, vis)) = self.perch_span(self.perch_hwnd) else {
            return;
        };
        let delta = match self.perch_last_left {
            Some(prev) => vis.left - prev,
            None => 0,
        };
        self.pet.set_bounds(lo, hi);
        if delta != 0 {
            self.pet.set_x(self.pet.x() + delta);
        }
        self.perch_last_left = Some(vis.left);
    }

    /// End perching and restore taskbar-floor walking at the current X.
    fn leave_perch(&mut self) {
        self.perch_hwnd = HWND::default();
        self.perch_last_left = None;
        let (lo, hi) = self.walk_bounds();
        self.pet.set_bounds(lo, hi);
        self.pet.set_x(self.draw_x);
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
        if let Some(c) = &self.companion {
            let _ = unsafe {
                ShowWindow(
                    c.hwnd,
                    if show {
                        windows::Win32::UI::WindowsAndMessaging::SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                )
            };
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
        let mut flip = !self.pet.facing_right();
        let (dance_flip, hop) = dance_offset(&self.pet);
        if dance_flip {
            flip = !flip;
        }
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
        if !ensure_painter(&mut self.painter, w, h, &self.data_dir) {
            return;
        }
        let (dx, dy) = self.current_draw_pos();
        let dy = dy - hop;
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
        if let Some(f) = &self.falling {
            return (f.x, f.y.round() as i32);
        }
        match self.perch_y() {
            Some(y) => (self.pet.x(), y),
            None => (self.pet.x(), self.pet_y()),
        }
    }

    fn tick(&mut self) {
        if self.exiting {
            return;
        }
        // Perch maintenance: drop a dead/minimised/too-narrow perch,
        // otherwise keep walk bounds synced to the window's top span
        // (the pet paces along it and follows drags).
        if !self.perch_hwnd.0.is_null() {
            if self.perch_span(self.perch_hwnd).is_none() {
                self.leave_perch();
            } else {
                self.sync_perch_bounds();
            }
        }
        if self.encounter.is_some() {
            if self.pet.mode() != behavior::PetMode::Normal {
                // Sleep/HighLoad pauses the visit (animations only);
                // it resumes when the mode clears instead of cancelling.
                let counts = self.counts();
                let fps = self.avatar.fps();
                self.pet.advance_animation(ANIM_MS, counts, fps);
                if let Some(c) = &mut self.companion {
                    let cc = counts_for_avatar(&c.avatar);
                    let cf = c.avatar.fps();
                    c.pet.advance_animation(ANIM_MS, cc, cf);
                }
                self.companion_redraw();
            } else {
                self.encounter_tick();
            }
            self.redraw();
            return;
        }
        let counts = self.counts();
        let fps = self.avatar.fps();
        self.pet.step(ANIM_MS, counts, fps);
        self.update_falling();
        self.companion_tick();
        // Cat visits are rare: count down only while the dog roams solo,
        // then the cat appears for a chase/snuggle visit and leaves.
        if self.is_dog()
            && self.companion.is_none()
            && self.pet.mode() == behavior::PetMode::Normal
            && self.falling.is_none()
            && self.drag.is_none()
        {
            self.roam_ms = self.roam_ms.saturating_sub(ANIM_MS);
            if self.roam_ms == 0 {
                self.start_visit();
            }
        }
        self.redraw();
    }

    /// Gravity after a drag-drop onto empty space: accelerate downward
    /// until the pet reaches its monitor floor, then resume walking.
    fn update_falling(&mut self) {
        {
            let Some(f) = &mut self.falling else { return };
            let dt = ANIM_MS as f64 / 1000.0;
            f.vy = (f.vy + 1400.0 * dt).min(1100.0);
            f.y += f.vy * dt;
        }
        let (fx, fy) = match &self.falling {
            Some(f) => (f.x, f.y),
            None => return,
        };
        if fy >= self.floor_y(fx) as f64 {
            self.falling = None;
            self.pet.set_x(fx);
        }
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
        // Follow mode only: in Free Roam the pet stays on the window it
        // was dropped on and ignores foreground changes.
        if !self.settings.perch_enabled || self.settings.free_roam {
            return;
        }
        let hwnd = win32::top_level_window(hwnd);
        let scratch = self.scratchpad.as_ref().map(|s| s.hwnd);
        if win32::is_perchable(hwnd, self.hwnd, scratch) && self.perch_span(hwnd).is_some() {
            self.perch_hwnd = hwnd;
            self.perch_last_left = None;
            self.sync_perch_bounds();
            self.redraw();
        }
    }

    fn toggle_free_roam(&mut self) {
        self.settings.free_roam = !self.settings.free_roam;
        if self.settings.free_roam {
            // Free Roam is a perch sub-mode: turning it on enables perching
            // (the pet stays where it is — on its current window or floor).
            self.settings.perch_enabled = true;
        }
        self.save();
        if !self.settings.free_roam {
            // Back to Follow: perch on the current foreground window now.
            let fg = win32::foreground_window();
            if !fg.0.is_null() {
                self.on_foreground_changed(fg);
            }
        }
        self.redraw();
    }

    fn toggle_perch(&mut self) {
        self.settings.perch_enabled = !self.settings.perch_enabled;
        if !self.settings.perch_enabled {
            self.settings.free_roam = false;
            self.leave_perch();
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
        if !self.perch_hwnd.0.is_null() {
            self.sync_perch_bounds();
        }
        self.redraw();
        // The companion cat only visits while the dog is active; schedule
        // the first visit soon after the dog is selected.
        if self.is_dog() {
            if self.companion.is_none() && self.encounter.is_none() {
                self.roam_ms = FIRST_VISIT_MS;
            }
        } else {
            self.destroy_companion();
        }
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
                "Start with Windows ({})",
                if self.settings.start_with_windows {
                    "On"
                } else {
                    "Off"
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
            let freeroam_label = format!(
                "{} Free Roam (stay where dropped)",
                if self.settings.free_roam { "• " } else { "" }
            );
            let _ = AppendMenuW(menu, MF_STRING, MENU_FREEROAM, wide.get(&freeroam_label));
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
            MENU_FREEROAM => self.toggle_free_roam(),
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

/// Companion window proc: painting is driven externally via
/// `UpdateLayeredWindow`; this window is fully click-through.
unsafe extern "system" fn companion_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe {
        match msg {
            windows::Win32::UI::WindowsAndMessaging::WM_ERASEBKGND => {
                windows::Win32::Foundation::LRESULT(1)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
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
                // Grabbing the dog ends any cat visit (cat leaves).
                if app.encounter.is_some() {
                    app.encounter = None;
                    app.destroy_companion();
                    app.roam_ms = app.next_visit_interval();
                }
                app.falling = None;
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
                        // Drop onto whatever is under the cursor: a
                        // perchable window catches the pet; otherwise it
                        // falls with gravity to the taskbar floor.
                        let cur = win32::cursor_pos();
                        let fw = app.avatar.frame_width() as i32;
                        let fh = app.avatar.frame_height() as i32;
                        let (dx, dy) = pet::clamp_to_union(
                            &app.monitors,
                            cur.x - d.offset_x,
                            cur.y - d.offset_y,
                            fw,
                            fh,
                        );
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        // Hit tests often land on a client child (e.g.
                        // VS Code/Electron); resolve to the frame.
                        let under = win32::top_level_window(win32::window_from_point(cur));
                        app.refresh_visibility();
                        let scratch = app.scratchpad.as_ref().map(|s| s.hwnd);
                        if app.settings.perch_enabled
                            && win32::is_perchable(under, app.hwnd, scratch)
                            && app.perch_span(under).is_some()
                        {
                            app.perch_hwnd = under;
                            app.perch_last_left = None;
                            app.sync_perch_bounds();
                            app.pet.set_x(dx);
                        } else {
                            app.leave_perch();
                            app.falling = Some(FallingState {
                                x: dx,
                                y: dy as f64,
                                vy: 0.0,
                            });
                        }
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
                app.exiting = true;
                app.close_scratchpad();
                app.destroy_companion();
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
        let companion_class = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(companion_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: HICON::default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH::default(),
            lpszMenuName: windows::core::PCWSTR::null(),
            lpszClassName: w!("DesktopPetCompanion"),
        };
        if RegisterClassW(&companion_class) == 0 {
            storage::log_line(&data_dir, "RegisterClassW(Companion) failed");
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
            perch_last_left: None,
            falling: None,
            companion: None,
            exiting: false,
            encounter: None,
            roam_ms: FIRST_VISIT_MS,
            encounters_done: 0,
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
        if app_ref.is_dog() {
            app_ref.roam_ms = FIRST_VISIT_MS;
        }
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

//! Typed wrappers around the Win32 calls the pet needs.
//! All FFI lives here (architecture §3); the rest of the crate talks to
//! these helpers, never to raw `windows` calls.

use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{
    CloseHandle, FILETIME, HINSTANCE, HWND, LPARAM, POINT, RECT, SIZE, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::CreateBitmap;
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HDC, RGBQUAD, ReleaseDC, SelectObject,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TokenElevation};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
    RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::System::Threading::OpenProcessToken;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::{
    HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent, WINEVENTPROC,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, RegisterHotKey, SetFocus, UnregisterHotKey, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    ABM_GETTASKBARPOS, APPBARDATA, DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, NIF_ICON,
    NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, QUNS_BUSY,
    QUNS_RUNNING_D3D_FULL_SCREEN, SHAppBarMessage, SHQueryUserNotificationState, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, CreateWindowExW, EVENT_SYSTEM_FOREGROUND, EnumWindows, GA_ROOT,
    GWLP_HWNDPARENT, GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, ICONINFO, IsDialogMessageW, IsIconic, IsWindow, IsWindowVisible,
    IsZoomed, MSG, SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE, SendMessageW, SetWindowPos,
    SetWindowTextW, ShowWindow, ULW_ALPHA, WINDOW_EX_STYLE, WINDOW_LONG_PTR_INDEX, WINDOW_STYLE,
    WINEVENT_OUTOFCONTEXT,
};
use windows::core::{BOOL, PCWSTR};

/// `GWLP_EXSTYLE` (not exposed as a named const in windows 0.101).
const GWLP_EXSTYLE_VALUE: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX(-20);

/// Tray message posted to the pet window (WM_APP + 1).
pub const TRAY_CALLBACK_MSG: u32 = 0x8001;
const TRAY_ICON_ID: u32 = 1;
const TRAY_TIP: &str = "Desktop Pet";

/// True only for a D3D fullscreen app (game/video) — Sprint 3 hides the
/// pet entirely in this state. The broader BUSY state (DND/presentation)
/// instead puts the pet to sleep (see `is_busy`).
pub fn is_d3d_fullscreen() -> bool {
    matches!(unsafe { SHQueryUserNotificationState() }, Ok(s) if s == QUNS_RUNNING_D3D_FULL_SCREEN)
}

/// True when the shell reports the user as busy (Do Not Disturb /
/// presentation). The pet sleeps rather than hides in this state.
pub fn is_busy() -> bool {
    matches!(unsafe { SHQueryUserNotificationState() }, Ok(s) if s == QUNS_BUSY)
}

/// `(idle, kernel, user)` times in 100ns units from `GetSystemTimes`.
pub fn system_times() -> Option<(u64, u64, u64)> {
    unsafe {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        GetSystemTimes(
            Some(&mut idle as *mut FILETIME),
            Some(&mut kernel as *mut FILETIME),
            Some(&mut user as *mut FILETIME),
        )
        .ok()?;
        let to_u64 = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        Some((to_u64(&idle), to_u64(&kernel), to_u64(&user)))
    }
}

/// Physical memory load percentage (0-100) from `GlobalMemoryStatusEx`.
pub fn memory_load_pct() -> f64 {
    let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    match unsafe { GlobalMemoryStatusEx(&mut mem) } {
        Ok(()) => mem.dwMemoryLoad as f64,
        Err(_) => 0.0,
    }
}

/// One display monitor's full rect and work-area rect.
#[derive(Clone, Copy, Debug)]
pub struct DisplayMonitor {
    pub monitor: RECT,
    pub work: RECT,
}

/// Enumerate all monitors with their monitor/work rects.
pub fn monitors() -> Vec<DisplayMonitor> {
    unsafe extern "system" fn cb(
        hmonitor: HMONITOR,
        _hdc: windows::Win32::Graphics::Gdi::HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = unsafe { &mut *(lparam.0 as *mut Vec<HMONITOR>) };
        list.push(hmonitor);
        BOOL(1)
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(cb),
            LPARAM(&mut handles as *mut Vec<HMONITOR> as isize),
        )
    };
    let mut out = Vec::new();
    for h in handles {
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(h, &mut info) }.as_bool() {
            out.push(DisplayMonitor {
                monitor: info.rcMonitor,
                work: info.rcWork,
            });
        }
    }
    out
}

pub fn is_window(hwnd: HWND) -> bool {
    unsafe { IsWindow(Some(hwnd)) }.as_bool()
}

/// Install the system-wide foreground-change hook (out-of-context:
/// callbacks arrive on the installing thread's message queue).
pub fn install_foreground_hook(proc: WINEVENTPROC) -> HWINEVENTHOOK {
    unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            proc,
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    }
}

pub fn unhook_foreground_hook(hook: HWINEVENTHOOK) {
    if !hook.is_invalid() {
        let _ = unsafe { UnhookWinEvent(hook) };
    }
}

/// Taskbar rectangle via `SHAppBarMessage(ABM_GETTASKBARPOS)`.
pub fn taskbar_rect() -> Option<RECT> {
    let mut data: APPBARDATA = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
    unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut data) };
    let rc = data.rc;
    if rc.right > rc.left && rc.bottom > rc.top {
        Some(rc)
    } else {
        None
    }
}

/// Directory containing the running exe.
pub fn exe_dir() -> PathBuf {
    let mut buf = vec![0u16; 512];
    let len = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
    if len == 0 {
        return PathBuf::from(".");
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len.min(buf.len())]));
    path.parent().map(|p| p.to_path_buf()).unwrap_or(path)
}

pub fn cursor_pos() -> POINT {
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    pt
}

/// Move/resize a window without activating it.
pub fn move_window(
    hwnd: windows::Win32::Foundation::HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> windows::core::Result<()> {
    unsafe { SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE) }
}

/// Reusable layered-window painter: one memory DC + one DIB section for
/// the pet's lifetime (recreated only when the frame size changes).
/// Creating GDI objects per frame at 10 FPS churns handles and the heap;
/// reusing them keeps idle CPU/RAM flat.
pub struct LayeredPainter {
    mem_dc: HDC,
    dib: windows::Win32::Graphics::Gdi::HBITMAP,
    old: windows::Win32::Graphics::Gdi::HGDIOBJ,
    bits: *mut std::ffi::c_void,
    width: i32,
    height: i32,
}

impl LayeredPainter {
    pub fn new(width: i32, height: i32) -> windows::core::Result<Self> {
        unsafe {
            let screen_dc: HDC = GetDC(None);
            let mem_dc = CreateCompatibleDC(Some(screen_dc));
            let _ = ReleaseDC(None, screen_dc);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: windows::Win32::Graphics::Gdi::BI_RGB.0,
                ..Default::default()
            };
            bmi.bmiColors = [RGBQUAD::default()];
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(mem_dc, dib.into());
            Ok(LayeredPainter {
                mem_dc,
                dib,
                old,
                bits,
                width,
                height,
            })
        }
    }

    pub fn matches(&self, width: i32, height: i32) -> bool {
        self.width == width && self.height == height
    }

    /// Paint premultiplied BGRA pixels at (x, y) via `UpdateLayeredWindow`.
    pub fn draw(
        &self,
        hwnd: windows::Win32::Foundation::HWND,
        bgra: &[u8],
        x: i32,
        y: i32,
    ) -> windows::core::Result<()> {
        unsafe {
            if !self.bits.is_null() {
                std::ptr::copy_nonoverlapping(
                    bgra.as_ptr(),
                    self.bits as *mut u8,
                    bgra.len().min((self.width * self.height * 4) as usize),
                );
            }
            let dst = POINT { x, y };
            let src = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let blend = BLENDFUNCTION {
                BlendOp: 0, // AC_SRC_OVER
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: 1, // AC_SRC_ALPHA
            };
            windows::Win32::UI::WindowsAndMessaging::UpdateLayeredWindow(
                hwnd,
                None,
                Some(&dst),
                Some(&size),
                Some(self.mem_dc),
                Some(&src),
                windows::Win32::Foundation::COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }

    pub fn cleanup(&mut self) {
        unsafe {
            let _ = SelectObject(self.mem_dc, self.old);
            let _ = DeleteObject(self.dib.into());
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

/// Build an HICON from premultiplied BGRA pixels (for the tray).
/// Returns None on any failure; callers fall back to a stock icon.
pub fn icon_from_bgra(
    bgra: &[u8],
    width: i32,
    height: i32,
) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    unsafe {
        let screen_dc: HDC = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let result = icon_from_bgra_inner(mem_dc, bgra, width, height);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
        result
    }
}

unsafe fn icon_from_bgra_inner(
    mem_dc: HDC,
    bgra: &[u8],
    width: i32,
    height: i32,
) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: windows::Win32::Graphics::Gdi::BI_RGB.0,
            ..Default::default()
        };
        bmi.bmiColors = [RGBQUAD::default()];
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let color =
            CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(
                bgra.as_ptr(),
                bits as *mut u8,
                bgra.len().min(width as usize * height as usize * 4),
            );
        }
        let mask = CreateBitmap(width, height, 1, 1, None);
        if mask.is_invalid() {
            let _ = DeleteObject(color.into());
            return None;
        }
        let info = ICONINFO {
            fIcon: BOOL(0),
            xHotspot: 0,
            yHotspot: 0,
            hbmColor: color,
            hbmMask: mask,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

fn tray_data(
    hwnd: windows::Win32::Foundation::HWND,
    icon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ICON_ID;
    data.uCallbackMessage = TRAY_CALLBACK_MSG;
    data.hIcon = icon;
    let tip: Vec<u16> = TRAY_TIP.encode_utf16().take(data.szTip.len() - 1).collect();
    data.szTip[..tip.len()].copy_from_slice(&tip);
    data
}

pub fn tray_add(
    hwnd: windows::Win32::Foundation::HWND,
    icon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> bool {
    let mut data = tray_data(hwnd, icon);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool()
}

pub fn tray_remove(hwnd: windows::Win32::Foundation::HWND) {
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ICON_ID;
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

/// Full path of the running exe.
pub fn exe_path() -> PathBuf {
    let mut buf = vec![0u16; 512];
    let len = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
    if len == 0 {
        return PathBuf::from("desktop-pet.exe");
    }
    PathBuf::from(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

/// Register the global scratchpad hotkey: Ctrl+Alt+Space.
pub fn register_scratchpad_hotkey(hwnd: HWND, id: i32) -> windows::core::Result<()> {
    unsafe { RegisterHotKey(Some(hwnd), id, MOD_CONTROL | MOD_ALT, VK_SPACE.0 as u32) }
}

pub fn unregister_hotkey(hwnd: HWND, id: i32) {
    let _ = unsafe { UnregisterHotKey(Some(hwnd), id) };
}

/// Accept file drops (WM_DROPFILES) on a window.
pub fn drag_accept_files(hwnd: HWND) {
    unsafe { DragAcceptFiles(hwnd, true) }
}

/// Read all file paths from a DROPFILES payload, then finish the drop.
pub fn drop_paths_and_finish(hdrop_raw: isize) -> Vec<String> {
    unsafe {
        let hdrop = HDROP(hdrop_raw as *mut std::ffi::c_void);
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        let mut paths = Vec::new();
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, None);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; len as usize];
            let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
            let n = (copied as usize).min(buf.len());
            paths.push(String::from_utf16_lossy(&buf[..n]));
        }
        DragFinish(hdrop);
        paths
    }
}

/// Visible frame bounds (excluding DWM's invisible border), if available.
pub fn dwm_visible_rect(hwnd: HWND) -> Option<RECT> {
    let mut rc = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rc as *mut RECT as *mut std::ffi::c_void,
            std::mem::size_of::<RECT>() as u32,
        )
        .ok()?;
    }
    if rc.right > rc.left && rc.bottom > rc.top {
        Some(rc)
    } else {
        None
    }
}

pub fn foreground_window() -> HWND {
    unsafe { GetForegroundWindow() }
}

/// Topmost window containing a screen point.
pub fn window_from_point(pt: POINT) -> HWND {
    unsafe { windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(pt) }
}

/// Resolve a window (often a client child, e.g. Electron/Chromium
/// widgets) to its top-level ancestor. `GetAncestor(GA_ROOT)` stops at
/// the frame and does not follow owner links, so owned dialogs stay
/// themselves (and are rejected by `is_perchable`, as intended).
pub fn top_level_window(hwnd: HWND) -> HWND {
    if hwnd.0.is_null() {
        return hwnd;
    }
    unsafe { GetAncestor(hwnd, GA_ROOT) }
}

pub fn is_iconic(hwnd: HWND) -> bool {
    unsafe { IsIconic(hwnd) }.as_bool()
}

pub fn is_zoomed(hwnd: HWND) -> bool {
    unsafe { IsZoomed(hwnd) }.as_bool()
}

pub fn window_rect(hwnd: HWND) -> RECT {
    let mut rc = RECT::default();
    let _ = unsafe { GetWindowRect(hwnd, &mut rc) };
    rc
}

pub fn minimize_window(hwnd: HWND) {
    let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
}

pub fn restore_window(hwnd: HWND) {
    let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
    // A maximized window un-zooms asynchronously; measuring its frame
    // before the restore settles skews layout compensation. Poll briefly
    // (bounded, layout clicks only) until it reports unzoomed.
    for _ in 0..50 {
        if !is_zoomed(hwnd) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Full monitor rect (not work area) for the monitor showing `hwnd`.
pub fn monitor_rect_for_window(hwnd: HWND) -> RECT {
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            return info.rcMonitor;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}

/// True when the window's owning process is elevated (admin). Such
/// windows cannot be moved by this (non-elevated) pet — layouts skip
/// them. Any failure to determine this returns false (attempt, which
/// will fail harmlessly via UIPI, rather than skip a movable window).
pub fn is_elevated_window(hwnd: HWND) -> bool {
    unsafe {
        let mut pid: u32 = 0;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 || pid == 0 {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut token = windows::Win32::Foundation::HANDLE::default();
        let opened =
            OpenProcessToken(process, windows::Win32::Security::TOKEN_QUERY, &mut token).is_ok();
        let _ = CloseHandle(process);
        if !opened {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let queried = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut std::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            std::ptr::null_mut(),
        )
        .is_ok();
        let _ = CloseHandle(token);
        queried && elevation.TokenIsElevated != 0
    }
}

const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "DV2ControlHost",
];

fn window_class(hwnd: HWND) -> String {
    let mut buf = vec![0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

/// A normal top-level app window: visible, not minimised, not a tool
/// window, not owned (dialog-like), not a shell window.
fn is_layout_candidate(h: HWND) -> bool {
    unsafe { IsWindowVisible(h) }.as_bool()
        && !is_iconic(h)
        && (unsafe { GetWindowLongPtrW(h, GWLP_EXSTYLE_VALUE) } & 0x80) == 0 // WS_EX_TOOLWINDOW
        && unsafe { GetWindowLongPtrW(h, GWLP_HWNDPARENT) } == 0
        && !SHELL_CLASSES.contains(&window_class(h).as_str())
}

/// A window the pet may perch on: a layout candidate that is not ours.
pub fn is_perchable(h: HWND, pet: HWND, scratchpad: Option<HWND>) -> bool {
    !h.0.is_null() && h != pet && Some(h) != scratchpad && is_layout_candidate(h)
}

/// Top-level windows eligible for layout moving, in Z-order (EnumWindows
/// order). Excludes: our own windows, invisible/minimised windows, tool
/// windows, shell windows, and owned (dialog-like) windows.
pub fn eligible_windows(pet: HWND, scratchpad: Option<HWND>) -> Vec<HWND> {
    struct Collect {
        pet: HWND,
        scratchpad: Option<HWND>,
        out: Vec<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = unsafe { &mut *(lparam.0 as *mut Collect) };
        let excluded =
            |h: HWND| h == state.pet || Some(h) == state.scratchpad || !is_layout_candidate(h);
        if !excluded(hwnd) {
            state.out.push(hwnd);
        }
        BOOL(1)
    }
    let mut state = Collect {
        pet,
        scratchpad,
        out: Vec::new(),
    };
    let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut state as *mut Collect as isize)) };
    state.out
}

/// Work-area rect (monitor minus taskbar) for the monitor showing `hwnd`.
pub fn work_area_for_window(hwnd: HWND) -> RECT {
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            return info.rcWork;
        }
    }
    RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}

/// Send a window message with scalar params (checkbox gets, etc.).
pub fn send_message(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    unsafe { SendMessageW(hwnd, msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))).0 }
}

pub fn get_window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied.min(len) as usize])
    }
}

pub fn set_window_text(hwnd: HWND, text: &str) -> windows::core::Result<()> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    unsafe { SetWindowTextW(hwnd, PCWSTR::from_raw(wide.as_ptr())) }
}

pub fn set_focus(hwnd: HWND) {
    let _ = unsafe { SetFocus(Some(hwnd)) };
}

pub fn set_foreground(hwnd: HWND) {
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd) };
}

pub fn is_dialog_message(hwnd: HWND, msg: &MSG) -> bool {
    unsafe { IsDialogMessageW(hwnd, msg) }.as_bool()
}

/// Create any window (top-level or child control). All FFI stays here.
#[allow(clippy::too_many_arguments)]
pub fn create_window(
    exstyle: WINDOW_EX_STYLE,
    class: PCWSTR,
    title: PCWSTR,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parent: Option<HWND>,
    id: usize,
    instance: Option<HINSTANCE>,
    param: Option<*const std::ffi::c_void>,
) -> windows::core::Result<HWND> {
    unsafe {
        CreateWindowExW(
            exstyle,
            class,
            title,
            style,
            x,
            y,
            w,
            h,
            parent,
            if id == 0 {
                None
            } else {
                Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
                    id as *mut std::ffi::c_void,
                ))
            },
            instance,
            param,
        )
    }
}

// --- "Start with Windows" (ADR-0002): opt-in HKCU Run value only. ---

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE_NAME: &str = "DesktopPet";
const ERROR_SUCCESS: WIN32_ERROR = WIN32_ERROR(0);
const ERROR_FILE_NOT_FOUND: WIN32_ERROR = WIN32_ERROR(2);

fn open_run_key(
    desired: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Result<windows::Win32::System::Registry::HKEY, String> {
    let mut key = windows::Win32::System::Registry::HKEY::default();
    let wide_key: Vec<u16> = RUN_SUBKEY
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide_key.as_ptr()),
            Some(0),
            desired,
            &mut key,
        )
    };
    if err != ERROR_SUCCESS {
        return Err(format!("RegOpenKeyExW failed: {err:?}"));
    }
    Ok(key)
}

/// Write `HKCU\...\Run\DesktopPet = "<exe>"` (quoted path).
pub fn set_autostart(exe: &Path) -> Result<(), String> {
    let key = open_run_key(KEY_SET_VALUE | KEY_QUERY_VALUE)?;
    let data = format!("\"{}\"", exe.display());
    let mut wide: Vec<u16> = data.encode_utf16().collect();
    wide.push(0);
    let bytes: &[u8] =
        unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
    let name: Vec<u16> = RUN_VALUE_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let err = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            REG_SZ,
            Some(bytes),
        )
    };
    let _ = unsafe { RegCloseKey(key) };
    if err != ERROR_SUCCESS {
        return Err(format!("RegSetValueExW failed: {err:?}"));
    }
    Ok(())
}

/// Remove the Run value (missing value is success).
pub fn remove_autostart() -> Result<(), String> {
    let key = open_run_key(KEY_SET_VALUE | KEY_QUERY_VALUE)?;
    let name: Vec<u16> = RUN_VALUE_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let err = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(name.as_ptr())) };
    let _ = unsafe { RegCloseKey(key) };
    if err != ERROR_SUCCESS && err != ERROR_FILE_NOT_FOUND {
        return Err(format!("RegDeleteValueW failed: {err:?}"));
    }
    Ok(())
}

/// Owns NUL-terminated wide strings for `PCWSTR` parameters whose
/// buffers must outlive the call (menu labels, window titles).
/// Inner buffers are heap-stable, so returned pointers stay valid
/// as more strings are added.
pub struct WideStrings {
    bufs: Vec<Vec<u16>>,
}

impl WideStrings {
    pub fn new() -> Self {
        WideStrings { bufs: Vec::new() }
    }

    pub fn get(&mut self, s: &str) -> windows::core::PCWSTR {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.push(0);
        self.bufs.push(v);
        windows::core::PCWSTR::from_raw(self.bufs.last().unwrap().as_ptr())
    }
}

impl Default for WideStrings {
    fn default() -> Self {
        Self::new()
    }
}

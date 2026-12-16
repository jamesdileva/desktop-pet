//! Typed wrappers around the Win32 calls the pet needs.
//! All FFI lives here (architecture §3); the rest of the crate talks to
//! these helpers, never to raw `windows` calls.

use std::path::PathBuf;
use windows::Win32::Foundation::{POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::CreateBitmap;
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HDC, RGBQUAD, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::UI::Shell::{
    ABM_GETTASKBARPOS, APPBARDATA, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NOTIFYICONDATAW, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, SHAppBarMessage,
    SHQueryUserNotificationState, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetCursorPos, ICONINFO, SWP_NOACTIVATE, SetWindowPos, ULW_ALPHA,
};
use windows::core::BOOL;

/// Tray message posted to the pet window (WM_APP + 1).
pub const TRAY_CALLBACK_MSG: u32 = 0x8001;
const TRAY_ICON_ID: u32 = 1;
const TRAY_TIP: &str = "Desktop Pet";

/// True when a fullscreen app, presentation, or DND ("busy") state is active.
pub fn is_fullscreen_or_busy() -> bool {
    match unsafe { SHQueryUserNotificationState() } {
        Ok(state) => state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY,
        Err(_) => false,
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

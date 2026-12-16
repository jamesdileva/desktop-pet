//! One-click window layouts. Rectangle math is pure (unit-tested);
//! applying it uses the typed helpers in `win32`.

use crate::storage;
use crate::win32;
use std::path::Path;
use windows::Win32::Foundation::{HWND, RECT};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectI {
    pub fn from_rect(r: RECT) -> Self {
        RectI {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutKind {
    Split50,
    Center70,
    MainSidebar7030,
    MinimizeOthers,
}

/// Two equal vertical halves of the work area.
pub fn halves(work: RectI) -> (RectI, RectI) {
    let left_w = work.w / 2;
    (
        RectI {
            x: work.x,
            y: work.y,
            w: left_w,
            h: work.h,
        },
        RectI {
            x: work.x + left_w,
            y: work.y,
            w: work.w - left_w,
            h: work.h,
        },
    )
}

/// A `num/den` fraction slice of the work area, taking the left part.
pub fn left_fraction(work: RectI, num: i32, den: i32) -> (RectI, RectI) {
    let left_w = work.w * num / den;
    (
        RectI {
            x: work.x,
            y: work.y,
            w: left_w,
            h: work.h,
        },
        RectI {
            x: work.x + left_w,
            y: work.y,
            w: work.w - left_w,
            h: work.h,
        },
    )
}

/// A centred rect occupying `num/den` of the work area's width and height.
pub fn centered_fraction(work: RectI, num: i32, den: i32) -> RectI {
    let w = work.w * num / den;
    let h = work.h * num / den;
    RectI {
        x: work.x + (work.w - w) / 2,
        y: work.y + (work.h - h) / 2,
        w,
        h,
    }
}

/// Convert a desired *visible* (DWM frame) rect into the outer window
/// rect to pass to `SetWindowPos`, given the window's current outer and
/// visible rects. This absorbs DWM's invisible border (typically 7px)
/// so edges land exactly where intended.
pub fn outer_for_desired_visible(desired: RectI, outer: RectI, visible: RectI) -> RectI {
    RectI {
        x: desired.x - (visible.x - outer.x),
        y: desired.y - (visible.y - outer.y),
        w: desired.w + (outer.w - visible.w),
        h: desired.h + (outer.h - visible.h),
    }
}

/// Apply a layout preset. `active` is the window that was foreground when
/// the menu opened (captured by the caller before the menu steals focus);
/// `pet`/`scratchpad` windows are never moved.
pub fn apply(kind: LayoutKind, pet: HWND, scratchpad: Option<HWND>, active: HWND, data_dir: &Path) {
    let target = if active.0.is_null() || active == pet || Some(active) == scratchpad {
        pet
    } else {
        active
    };
    let work = RectI::from_rect(win32::work_area_for_window(target));
    let windows = win32::eligible_windows(pet, scratchpad);
    if windows.is_empty() {
        return;
    }
    let active_eligible = if windows.contains(&active) {
        active
    } else {
        windows[0]
    };

    match kind {
        LayoutKind::Split50 => {
            let (left, right) = halves(work);
            place(windows[0], left, data_dir);
            if let Some(second) = windows.get(1) {
                place(*second, right, data_dir);
            }
        }
        LayoutKind::Center70 => {
            place(active_eligible, centered_fraction(work, 7, 10), data_dir);
        }
        LayoutKind::MainSidebar7030 => {
            let (main_area, side_area) = left_fraction(work, 7, 10);
            place(active_eligible, main_area, data_dir);
            if let Some(second) = windows.iter().find(|w| **w != active_eligible) {
                place(*second, side_area, data_dir);
            }
        }
        LayoutKind::MinimizeOthers => {
            for w in windows {
                if w != active_eligible {
                    if win32::is_elevated_window(w) {
                        storage::log_line(
                            data_dir,
                            &format!("layout: skipped minimizing elevated window {w:?}"),
                        );
                    } else {
                        win32::minimize_window(w);
                    }
                }
            }
        }
    }
}

fn place(hwnd: HWND, desired_visible: RectI, data_dir: &Path) {
    if win32::is_elevated_window(hwnd) {
        // UIPI: a non-elevated process cannot move elevated windows.
        // Skip cleanly (never half-move) and say so in the log.
        storage::log_line(
            data_dir,
            &format!("layout: skipped elevated window {hwnd:?}"),
        );
        return;
    }
    if win32::is_zoomed(hwnd) {
        win32::restore_window(hwnd); // restores and waits to settle
    }
    let outer = RectI::from_rect(win32::window_rect(hwnd));
    let visible = win32::dwm_visible_rect(hwnd)
        .map(RectI::from_rect)
        .unwrap_or(outer);
    let target = outer_for_desired_visible(desired_visible, outer, visible);
    // Elevated windows refuse SetWindowPos via UIPI; the Err is ignored
    // on purpose (skip silently, architecture §7).
    let _ = win32::move_window(hwnd, target.x, target.y, target.w, target.h);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work() -> RectI {
        RectI {
            x: 0,
            y: 0,
            w: 1920,
            h: 1040, // 1080p minus a 40px taskbar
        }
    }

    #[test]
    fn halves_split_work_area() {
        let (l, r) = halves(work());
        assert_eq!(
            l,
            RectI {
                x: 0,
                y: 0,
                w: 960,
                h: 1040
            }
        );
        assert_eq!(
            r,
            RectI {
                x: 960,
                y: 0,
                w: 960,
                h: 1040
            }
        );
    }

    #[test]
    fn fractions_and_center() {
        let (l, r) = left_fraction(work(), 7, 10);
        assert_eq!(l.w, 1344);
        assert_eq!((r.x, r.w), (1344, 576));
        let c = centered_fraction(work(), 7, 10);
        assert_eq!(
            c,
            RectI {
                x: 288,
                y: 156,
                w: 1344,
                h: 728
            }
        );
    }

    #[test]
    fn outer_compensates_dwm_invisible_border() {
        // Outer window offset by (100,100); DWM visible frame inset 7px
        // left/top and 7px right/bottom (7px invisible borders).
        let outer = RectI {
            x: 100,
            y: 100,
            w: 814,
            h: 614,
        };
        let visible = RectI {
            x: 107,
            y: 107,
            w: 800,
            h: 600,
        };
        let desired = RectI {
            x: 0,
            y: 0,
            w: 960,
            h: 1040,
        };
        let target = outer_for_desired_visible(desired, outer, visible);
        assert_eq!(
            target,
            RectI {
                x: -7,
                y: -7,
                w: 974,
                h: 1054
            }
        );
    }
}

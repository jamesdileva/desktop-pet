//! System-load sampling decisions (pure logic; sampling itself is in
//! `win32`). Maps CPU/RAM samples + the shell busy state to a pet mode.

/// CPU% at/above which the pet switches to the exertion animation.
pub const CPU_HIGH_ENTER: f64 = 75.0;
/// CPU% below which (with RAM also below its exit threshold) it recovers.
pub const CPU_HIGH_EXIT: f64 = 60.0;
/// RAM% (physical memory load) enter threshold. The blueprint said 85%,
/// but `dwMemoryLoad` idles in the mid-80s on memory-pressured dev
/// machines (standby/compression behaviour), which would pin the pet in
/// HighLoad permanently; 90% keeps the intent (genuinely pegged RAM)
/// without the false positive. Documented deviation, Sprint 3 audit.
pub const MEM_HIGH_ENTER: f64 = 90.0;
/// RAM% exit threshold.
pub const MEM_HIGH_EXIT: f64 = 85.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PetMode {
    Normal,
    HighLoad,
    Sleep,
}

/// CPU busy percentage from two `GetSystemTimes` samples
/// `(idle, kernel, user)` in 100ns units. Kernel time includes idle.
pub fn cpu_percent(prev: (u64, u64, u64), now: (u64, u64, u64)) -> f64 {
    let idle_d = now.0.saturating_sub(prev.0) as f64;
    let kernel_d = now.1.saturating_sub(prev.1) as f64;
    let user_d = now.2.saturating_sub(prev.2) as f64;
    let total = kernel_d + user_d;
    if total <= 0.0 {
        return 0.0;
    }
    ((1.0 - idle_d / total) * 100.0).clamp(0.0, 100.0)
}

/// Hysteresis tracker for the high-load condition so the pet does not
/// flap between animations when load hovers at a threshold. CPU and RAM
/// latch independently: recovery from a CPU spike only needs CPU to fall,
/// even if RAM stays elevated (and vice versa).
#[derive(Clone, Copy, Debug, Default)]
pub struct LoadMonitor {
    cpu_high: bool,
    mem_high: bool,
}

impl LoadMonitor {
    pub fn new() -> Self {
        LoadMonitor {
            cpu_high: false,
            mem_high: false,
        }
    }

    /// Feed one (cpu%, mem%) sample; returns the high-load condition.
    pub fn update(&mut self, cpu_pct: f64, mem_pct: f64) -> bool {
        if self.cpu_high {
            if cpu_pct < CPU_HIGH_EXIT {
                self.cpu_high = false;
            }
        } else if cpu_pct >= CPU_HIGH_ENTER {
            self.cpu_high = true;
        }
        if self.mem_high {
            if mem_pct < MEM_HIGH_EXIT {
                self.mem_high = false;
            }
        } else if mem_pct >= MEM_HIGH_ENTER {
            self.mem_high = true;
        }
        self.cpu_high || self.mem_high
    }
}

/// Pick the pet mode. Shell "busy" (DND / presentation) wins over load:
/// a sleeping pet stays asleep through a load spike.
pub fn pick_mode(high_load: bool, busy: bool) -> PetMode {
    if busy {
        PetMode::Sleep
    } else if high_load {
        PetMode::HighLoad
    } else {
        PetMode::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_percent_math() {
        // 100 units total time, 25 idle -> 75% busy.
        let prev = (0, 0, 0);
        let now = (25, 60, 40);
        assert!((cpu_percent(prev, now) - 75.0).abs() < 1e-9);
        // No elapsed time -> 0.
        assert_eq!(cpu_percent(now, now), 0.0);
        // All idle -> 0.
        assert_eq!(cpu_percent((0, 0, 0), (100, 100, 0)), 0.0);
    }

    #[test]
    fn hysteresis_enter_exit() {
        let mut m = LoadMonitor::new();
        assert!(!m.update(50.0, 50.0));
        assert!(m.update(80.0, 10.0)); // CPU enter
        assert!(m.update(70.0, 10.0)); // above CPU exit -> stays high
        assert!(!m.update(59.0, 82.0)); // CPU recovers; RAM never entered -> normal
        assert!(m.update(10.0, 95.0)); // RAM enter
        assert!(m.update(10.0, 87.0)); // RAM above exit -> stays
        assert!(!m.update(10.0, 84.0)); // RAM releases
        // CPU latch releases independently of elevated (but sub-enter) RAM.
        assert!(m.update(90.0, 86.0));
        assert!(!m.update(20.0, 86.0));
    }

    #[test]
    fn pick_mode_priority() {
        assert_eq!(pick_mode(false, false), PetMode::Normal);
        assert_eq!(pick_mode(true, false), PetMode::HighLoad);
        assert_eq!(pick_mode(false, true), PetMode::Sleep);
        assert_eq!(pick_mode(true, true), PetMode::Sleep);
    }
}

//! Pet state machine and movement. Pure logic: no Win32, no disk (architecture §3).

/// How long the pet walks before pausing for an idle beat.
const WALK_MS: u32 = 6_000;
/// Idle pause between walks.
const IDLE_MS: u32 = 2_000;
/// Duration of the click "interact" reaction.
const INTERACT_MS: u32 = 1_200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PetState {
    Walk,
    Idle,
    Interact,
}

impl PetState {
    /// Avatar-pack state name for this pet state.
    pub fn avatar_name(self) -> &'static str {
        match self {
            PetState::Walk => "walk",
            PetState::Idle => "idle",
            PetState::Interact => "interact",
        }
    }
}

/// Frame counts per state, taken from the loaded avatar manifest.
#[derive(Clone, Copy, Debug)]
pub struct FrameCounts {
    pub walk: u32,
    pub idle: u32,
    pub interact: u32,
}

impl FrameCounts {
    pub fn for_state(&self, state: PetState) -> u32 {
        (match state {
            PetState::Walk => self.walk,
            PetState::Idle => self.idle,
            PetState::Interact => self.interact,
        })
        .max(1)
    }
}

pub struct Pet {
    x: f64,
    min_x: f64,
    max_x: f64,
    facing_right: bool,
    state: PetState,
    state_elapsed_ms: u32,
    frame: u32,
    frame_accum_ms: u32,
    speed_px_per_sec: f64,
}

impl Pet {
    pub fn new(x: i32, min_x: i32, max_x: i32) -> Self {
        let (min_x, max_x) = ordered(min_x, max_x);
        Pet {
            x: (x as f64).clamp(min_x, max_x),
            min_x,
            max_x,
            facing_right: true,
            state: PetState::Walk,
            state_elapsed_ms: 0,
            frame: 0,
            frame_accum_ms: 0,
            speed_px_per_sec: 28.0,
        }
    }

    /// Current X position in physical pixels (the window's left edge).
    pub fn x(&self) -> i32 {
        self.x.round() as i32
    }

    pub fn state(&self) -> PetState {
        self.state
    }

    pub fn frame(&self) -> u32 {
        self.frame
    }

    pub fn facing_right(&self) -> bool {
        self.facing_right
    }

    /// Update bounds (e.g. after a display/taskbar change) and clamp inside.
    pub fn set_bounds(&mut self, min_x: i32, max_x: i32) {
        let (min_x, max_x) = ordered(min_x, max_x);
        self.min_x = min_x;
        self.max_x = max_x;
        self.x = self.x.clamp(min_x, max_x);
    }

    /// Trigger the click reaction (ignored while already reacting).
    pub fn interact(&mut self) {
        if self.state != PetState::Interact {
            self.state = PetState::Interact;
            self.state_elapsed_ms = 0;
            self.frame = 0;
            self.frame_accum_ms = 0;
        }
    }

    /// Advance the pet by `dt_ms` milliseconds.
    pub fn step(&mut self, dt_ms: u32, counts: FrameCounts, fps: u32) {
        self.state_elapsed_ms = self.state_elapsed_ms.saturating_add(dt_ms);
        match self.state {
            PetState::Interact if self.state_elapsed_ms >= INTERACT_MS => {
                self.enter(PetState::Walk);
            }
            PetState::Idle if self.state_elapsed_ms >= IDLE_MS => {
                self.enter(PetState::Walk);
            }
            PetState::Walk if self.state_elapsed_ms >= WALK_MS => {
                self.enter(PetState::Idle);
            }
            _ => {}
        }

        if self.state == PetState::Walk {
            let dir = if self.facing_right { 1.0 } else { -1.0 };
            self.x += dir * self.speed_px_per_sec * (dt_ms as f64 / 1000.0);
            if self.x >= self.max_x {
                self.x = self.max_x;
                self.facing_right = false;
            } else if self.x <= self.min_x {
                self.x = self.min_x;
                self.facing_right = true;
            }
        }

        let interval = (1000 / fps.max(1)).max(1);
        self.frame_accum_ms += dt_ms;
        while self.frame_accum_ms >= interval {
            self.frame_accum_ms -= interval;
            let n = counts.for_state(self.state);
            self.frame = (self.frame + 1) % n;
        }
    }

    fn enter(&mut self, state: PetState) {
        self.state = state;
        self.state_elapsed_ms = 0;
        self.frame = 0;
        self.frame_accum_ms = 0;
    }
}

fn ordered(min_x: i32, max_x: i32) -> (f64, f64) {
    let (a, b) = (min_x as f64, max_x as f64);
    if a <= b { (a, b) } else { (b, a) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts() -> FrameCounts {
        FrameCounts {
            walk: 6,
            idle: 4,
            interact: 5,
        }
    }

    #[test]
    fn walks_right_then_bounces_at_right_edge() {
        let mut pet = Pet::new(95, 0, 100);
        pet.step(1000, counts(), 10); // 28px -> clamped at 100, now facing left
        assert_eq!(pet.x(), 100);
        assert!(!pet.facing_right());
        pet.step(1000, counts(), 10);
        assert_eq!(pet.x(), 72);
    }

    #[test]
    fn bounces_at_left_edge() {
        let mut pet = Pet::new(5, 0, 100);
        pet.facing_right = false;
        pet.step(1000, counts(), 10);
        assert_eq!(pet.x(), 0);
        assert!(pet.facing_right());
    }

    #[test]
    fn walk_transitions_to_idle_after_walk_ms() {
        let mut pet = Pet::new(0, 0, 10_000);
        pet.step(WALK_MS, counts(), 10);
        assert_eq!(pet.state(), PetState::Idle);
        pet.step(IDLE_MS, counts(), 10);
        assert_eq!(pet.state(), PetState::Walk);
    }

    #[test]
    fn interact_then_back_to_walk() {
        let mut pet = Pet::new(50, 0, 100);
        pet.interact();
        assert_eq!(pet.state(), PetState::Interact);
        pet.step(INTERACT_MS - 1, counts(), 10);
        assert_eq!(pet.state(), PetState::Interact);
        pet.step(1, counts(), 10);
        assert_eq!(pet.state(), PetState::Walk);
    }

    #[test]
    fn frames_cycle_within_state_count() {
        let mut pet = Pet::new(0, 0, 10_000);
        pet.step(350, counts(), 10); // 3 frames at 10fps
        assert_eq!(pet.frame(), 3);
        pet.step(300, counts(), 10); // 6th frame time -> wraps 6 walk frames to 0
        assert_eq!(pet.frame(), 0);
    }

    #[test]
    fn set_bounds_clamps_position() {
        let mut pet = Pet::new(500, 0, 1000);
        pet.set_bounds(0, 200);
        assert_eq!(pet.x(), 200);
    }
}

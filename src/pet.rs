//! Pet state machine. Drawing lives in the binary's `render` module.

/// Which character is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PetKind {
    Cat,
    Blob,
    Ghost,
}

impl PetKind {
    pub const ALL: [PetKind; 3] = [PetKind::Cat, PetKind::Blob, PetKind::Ghost];
    /// Config-file name.
    pub fn name(self) -> &'static str {
        match self {
            PetKind::Cat => "cat",
            PetKind::Blob => "blob",
            PetKind::Ghost => "ghost",
        }
    }
    /// Menu label.
    pub fn label(self) -> &'static str {
        match self {
            PetKind::Cat => "Cat",
            PetKind::Blob => "Blob",
            PetKind::Ghost => "Ghost",
        }
    }
    /// Parses a config name; unknown names fall back to the cat.
    pub fn from_name(s: &str) -> PetKind {
        match s.trim().to_ascii_lowercase().as_str() {
            "blob" => PetKind::Blob,
            "ghost" => PetKind::Ghost,
            _ => PetKind::Cat,
        }
    }
}

/// Behaviour state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PetState {
    Idle,
    Hover,
    Happy,
    Sleep,
}

/// How long the happy bounce/hearts last, seconds.
pub const HAPPY_SECS: f32 = 1.4;

/// Pet logic. Time is passed in (seconds) so tests are deterministic.
#[derive(Clone, Debug)]
pub struct Pet {
    pub kind: PetKind,
    pub state: PetState,
    /// Time the current state began.
    pub since: f32,
    /// Seconds of inactivity before falling asleep.
    pub sleep_after: f32,
    hovering: bool,
    last_activity: f32,
}

impl Pet {
    pub fn new(kind: PetKind, sleep_after: f32, now: f32) -> Self {
        Self { kind, state: PetState::Idle, since: now, sleep_after, hovering: false, last_activity: now }
    }
    fn set(&mut self, s: PetState, now: f32) {
        if self.state != s {
            self.state = s;
            self.since = now;
        }
    }
    /// Pointer entered the pet. Wakes it up.
    pub fn hover(&mut self, now: f32) {
        self.hovering = true;
        self.last_activity = now;
        if self.state != PetState::Happy {
            self.set(PetState::Hover, now);
        }
    }
    /// Pointer left the pet.
    pub fn leave(&mut self, now: f32) {
        self.hovering = false;
        self.last_activity = now;
        if self.state == PetState::Hover {
            self.set(PetState::Idle, now);
        }
    }
    /// Pet was clicked: bounce and hearts.
    pub fn click(&mut self, now: f32) {
        self.last_activity = now;
        self.set(PetState::Happy, now);
    }
    /// Keeps the pet awake (called while music plays). Wakes it if asleep.
    pub fn nudge(&mut self, now: f32) {
        self.last_activity = now;
        if self.state == PetState::Sleep {
            self.set(PetState::Idle, now);
        }
    }
    /// Time-based transitions. Call every frame.
    pub fn tick(&mut self, now: f32) {
        match self.state {
            PetState::Happy if now - self.since >= HAPPY_SECS => {
                self.last_activity = now;
                let next = if self.hovering { PetState::Hover } else { PetState::Idle };
                self.set(next, now);
            }
            PetState::Idle if now - self.last_activity >= self.sleep_after => {
                self.set(PetState::Sleep, now)
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_hover_sleep() {
        let mut p = Pet::new(PetKind::Cat, 10.0, 0.0);
        p.hover(1.0);
        assert_eq!(p.state, PetState::Hover);
        p.tick(100.0);
        assert_eq!(p.state, PetState::Hover, "never sleeps while hovered");
        p.leave(100.0);
        assert_eq!(p.state, PetState::Idle);
        p.tick(105.0);
        assert_eq!(p.state, PetState::Idle);
        p.tick(110.5);
        assert_eq!(p.state, PetState::Sleep);
        p.hover(111.0);
        assert_eq!(p.state, PetState::Hover);
    }
    #[test]
    fn click_happy_then_idle() {
        let mut p = Pet::new(PetKind::Blob, 10.0, 0.0);
        p.click(2.0);
        assert_eq!(p.state, PetState::Happy);
        p.tick(3.0);
        assert_eq!(p.state, PetState::Happy);
        p.tick(3.5);
        assert_eq!(p.state, PetState::Idle);
    }
    #[test]
    fn nudge_wakes_and_prevents_sleep() {
        let mut p = Pet::new(PetKind::Cat, 10.0, 0.0);
        p.tick(11.0);
        assert_eq!(p.state, PetState::Sleep);
        p.nudge(12.0);
        assert_eq!(p.state, PetState::Idle);
        p.nudge(20.0);
        p.tick(25.0);
        assert_eq!(p.state, PetState::Idle);
    }
    #[test]
    fn kind_names() {
        assert_eq!(PetKind::from_name("GHOST"), PetKind::Ghost);
        assert_eq!(PetKind::from_name("??"), PetKind::Cat);
    }
}

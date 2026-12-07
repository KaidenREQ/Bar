//! Countdown / Pomodoro timer. Time is passed in (seconds) so it is deterministic in tests.

/// A countdown that can chain into a follow-up (e.g. focus → break).
#[derive(Clone, Debug)]
pub struct Timer {
    end: f64,
    pub label: String,
    next: Option<(f64, String)>,
}

impl Timer {
    pub fn new(now: f64, secs: f64, label: &str, next: Option<(f64, &str)>) -> Self {
        Self { end: now + secs, label: label.into(), next: next.map(|(s, l)| (s, l.to_string())) }
    }
    /// Seconds left (never negative).
    pub fn remaining(&self, now: f64) -> f64 {
        (self.end - now).max(0.0)
    }
    pub fn finished(&self, now: f64) -> bool {
        now >= self.end
    }
    /// Consumes a finished timer and returns the chained one, if any.
    pub fn advance(self, now: f64) -> Option<Timer> {
        self.next.map(|(s, l)| Timer::new(now, s, &l, None))
    }
}

/// `mm:ss`, rounding up so the display hits 00:00 exactly when the timer fires.
pub fn format_remaining(secs: f64) -> String {
    let s = secs.max(0.0).ceil() as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_down_and_finishes() {
        let t = Timer::new(100.0, 10.0, "Tea", None);
        assert_eq!(t.remaining(104.0), 6.0);
        assert!(!t.finished(109.9));
        assert!(t.finished(110.0));
        assert_eq!(t.remaining(200.0), 0.0);
        assert!(t.advance(110.0).is_none());
    }
    #[test]
    fn pomodoro_chains() {
        let t = Timer::new(0.0, 1500.0, "Focus", Some((300.0, "Break")));
        let b = t.advance(1500.0).unwrap();
        assert_eq!(b.label, "Break");
        assert_eq!(b.remaining(1500.0), 300.0);
    }
    #[test]
    fn formatting() {
        assert_eq!(format_remaining(1471.2), "24:32");
        assert_eq!(format_remaining(0.0), "00:00");
        assert_eq!(format_remaining(59.0), "00:59");
    }
}

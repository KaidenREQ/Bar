//! Beat detection from the system output peak level (0..1). Pure logic.
//!
//! Feed it `IAudioMeterInformation::GetPeakValue()` each frame. `pulse` jumps to 1 on a
//! detected beat and decays; `level` is a smoothed loudness. The pet and equalizer use them.

/// Envelope-follower beat detector.
#[derive(Clone, Debug, Default)]
pub struct BeatDetector {
    avg: f32,
    prev: f32,
    cooldown: f32,
    /// 1.0 right after a beat, decays to 0.
    pub pulse: f32,
    /// Smoothed loudness 0..1.
    pub level: f32,
    /// Total beats so far (use parity to alternate the pet's sway direction).
    pub count: u32,
}

impl BeatDetector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Advances by `dt` seconds with the latest `peak` (0..1).
    pub fn update(&mut self, peak: f32, dt: f32) {
        let peak = peak.clamp(0.0, 1.0);
        self.level += (peak - self.level) * (dt * 18.0).min(1.0);
        self.avg += (peak - self.avg) * (dt * 1.5).min(1.0);
        self.cooldown -= dt;
        self.pulse = (self.pulse - dt * 4.5).max(0.0);
        if peak > 0.01 && peak > self.avg * 1.30 && peak > self.prev && self.cooldown <= 0.0 {
            self.pulse = 1.0;
            self.cooldown = 0.18;
            self.count = self.count.wrapping_add(1);
        }
        self.prev = peak;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_signal_has_no_beats_after_settling() {
        let mut b = BeatDetector::new();
        for _ in 0..300 {
            b.update(0.3, 1.0 / 30.0);
        }
        let c = b.count;
        for _ in 0..120 {
            b.update(0.3, 1.0 / 30.0);
        }
        assert_eq!(b.count, c);
    }

    #[test]
    fn spike_triggers_one_beat_and_decays() {
        let mut b = BeatDetector::new();
        for _ in 0..90 {
            b.update(0.1, 1.0 / 30.0);
        }
        let c = b.count;
        b.update(0.8, 1.0 / 30.0);
        assert_eq!(b.count, c + 1);
        assert_eq!(b.pulse, 1.0);
        b.update(0.9, 1.0 / 30.0); // cooldown blocks a double trigger
        assert_eq!(b.count, c + 1);
        for _ in 0..30 {
            b.update(0.1, 1.0 / 30.0);
        }
        assert_eq!(b.pulse, 0.0);
    }

    #[test]
    fn silence_decays_level() {
        let mut b = BeatDetector::new();
        b.update(1.0, 0.1);
        for _ in 0..60 {
            b.update(0.0, 1.0 / 30.0);
        }
        assert!(b.level < 0.01);
    }
}

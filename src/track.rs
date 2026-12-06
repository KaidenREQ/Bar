//! Platform-independent snapshot of the current media track.
use std::time::Instant;

/// What the island shows about the current song.
#[derive(Clone, Debug)]
pub struct TrackInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Source app id (SMTC `SourceAppUserModelId`).
    pub source: String,
    pub playing: bool,
    /// Position at `stamp`, seconds.
    pub position: f64,
    pub duration: f64,
    /// 128x128 RGBA album art, if any.
    pub art: Option<Vec<u8>>,
    pub stamp: Instant,
}

impl TrackInfo {
    /// Playback progress 0..1, extrapolated from the snapshot time while playing.
    pub fn progress(&self) -> f32 {
        if self.duration <= 0.0 {
            return 0.0;
        }
        let extra = if self.playing { self.stamp.elapsed().as_secs_f64() } else { 0.0 };
        ((self.position + extra) / self.duration).clamp(0.0, 1.0) as f32
    }
    /// Same song (ignores play state and position).
    pub fn same_track(&self, o: &TrackInfo) -> bool {
        self.title == o.title && self.artist == o.artist && self.album == o.album && self.source == o.source
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_paused() {
        let t = TrackInfo { title: "a".into(), artist: "b".into(), album: "c".into(), source: "s".into(), playing: false, position: 30.0, duration: 60.0, art: None, stamp: Instant::now() };
        assert_eq!(t.progress(), 0.5);
    }
}

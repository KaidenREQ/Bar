//! Chooses which SMTC session to show. Pure logic, testable without WinRT.

/// Minimal description of a media session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    /// `SourceAppUserModelId`, e.g. `Spotify.exe` or `SpotifyAB.SpotifyMusic_...!Spotify`.
    pub app_id: String,
    pub playing: bool,
}

/// True when the app id belongs to Spotify.
pub fn is_spotify(app_id: &str) -> bool {
    app_id.to_ascii_lowercase().contains("spotify")
}

/// Picks the session to display and returns its index.
///
/// Priority: Spotify (a playing Spotify session first) → the system's current
/// session → first playing session → first session.
pub fn pick_session(sessions: &[SessionInfo], current: Option<&str>) -> Option<usize> {
    if sessions.is_empty() {
        return None;
    }
    let spotify = sessions
        .iter()
        .position(|s| is_spotify(&s.app_id) && s.playing)
        .or_else(|| sessions.iter().position(|s| is_spotify(&s.app_id)));
    if spotify.is_some() {
        return spotify;
    }
    if let Some(cur) = current {
        if let Some(i) = sessions.iter().position(|s| s.app_id == cur) {
            return Some(i);
        }
    }
    sessions.iter().position(|s| s.playing).or(Some(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(id: &str, playing: bool) -> SessionInfo {
        SessionInfo { app_id: id.into(), playing }
    }
    #[test]
    fn prefers_spotify_even_if_not_current() {
        let v = [s("chrome.exe", true), s("Spotify.exe", false)];
        assert_eq!(pick_session(&v, Some("chrome.exe")), Some(1));
    }
    #[test]
    fn prefers_playing_spotify() {
        let v = [s("SpotifyAB.SpotifyMusic_x!Spotify", false), s("Spotify.exe", true)];
        assert_eq!(pick_session(&v, None), Some(1));
    }
    #[test]
    fn falls_back_to_current() {
        let v = [s("a.exe", false), s("b.exe", true)];
        assert_eq!(pick_session(&v, Some("a.exe")), Some(0));
    }
    #[test]
    fn falls_back_to_playing_then_first() {
        let v = [s("a.exe", false), s("b.exe", true)];
        assert_eq!(pick_session(&v, None), Some(1));
        let v = [s("a.exe", false), s("b.exe", false)];
        assert_eq!(pick_session(&v, None), Some(0));
    }
    #[test]
    fn empty_is_none() {
        assert_eq!(pick_session(&[], None), None);
    }
}

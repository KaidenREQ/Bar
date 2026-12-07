//! SMTC (System Media Transport Controls) integration — event driven, no polling.
//!
//! A dedicated MTA thread owns the session manager. Any session/playback/timeline
//! change triggers `Core::refresh`, which picks a session (Spotify first), builds a
//! `TrackInfo`, stores it in `MediaShared`, and posts `WM_MEDIA` to the UI window.
use island_core::config::log_line;
use island_core::select::{pick_session, SessionInfo};
use island_core::track::TrackInfo;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use windows::core::Result as WinResult;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Props,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the island window when media state changed.
pub const WM_MEDIA: u32 = WM_APP + 2;

/// State shared between the SMTC thread and the UI thread.
#[derive(Default)]
pub struct MediaShared {
    pub track: Option<TrackInfo>,
    pub session: Option<Session>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Core {
    mgr: Manager,
    shared: Arc<Mutex<MediaShared>>,
    hwnd: isize,
    subscribed: Mutex<HashSet<String>>,
    art_cache: Mutex<Option<(String, Option<Vec<u8>>)>>,
}

impl Core {
    fn refresh(self: &Arc<Self>) {
        if let Err(e) = self.refresh_inner() {
            log_line(&format!("media refresh failed: {e}"));
            let mut g = lock(&self.shared);
            g.track = None;
        }
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as _), WM_MEDIA, WPARAM(0), LPARAM(0));
        }
    }

    fn refresh_inner(self: &Arc<Self>) -> WinResult<()> {
        let mut infos = Vec::new();
        let mut sessions = Vec::new();
        for s in self.mgr.GetSessions()? {
            let id = s.SourceAppUserModelId()?.to_string();
            let playing = s
                .GetPlaybackInfo()
                .and_then(|i| i.PlaybackStatus())
                .map(|st| st == Status::Playing)
                .unwrap_or(false);
            infos.push(SessionInfo { app_id: id, playing });
            sessions.push(s);
        }
        self.subscribe_new(&infos, &sessions);
        let current = self
            .mgr
            .GetCurrentSession()
            .ok()
            .and_then(|s| s.SourceAppUserModelId().ok())
            .map(|h| h.to_string());
        match pick_session(&infos, current.as_deref()) {
            None => {
                let mut g = lock(&self.shared);
                g.track = None;
                g.session = None;
            }
            Some(i) => {
                let s = sessions[i].clone();
                let track = self.build_track(&s, &infos[i]);
                let mut g = lock(&self.shared);
                g.session = Some(s);
                match track {
                    Ok(t) => g.track = Some(t),
                    Err(e) => {
                        log_line(&format!("track build failed: {e}"));
                        g.track = None;
                    }
                }
            }
        }
        Ok(())
    }

    fn subscribe_new(self: &Arc<Self>, infos: &[SessionInfo], sessions: &[Session]) {
        let mut set = lock(&self.subscribed);
        set.retain(|id| infos.iter().any(|i| &i.app_id == id));
        for (info, s) in infos.iter().zip(sessions) {
            if set.insert(info.app_id.clone()) {
                if let Err(e) = self.hook(s) {
                    log_line(&format!("subscribe failed for {}: {e}", info.app_id));
                    set.remove(&info.app_id);
                }
            }
        }
    }

    fn hook(self: &Arc<Self>, s: &Session) -> WinResult<()> {
        let c = self.clone();
        s.MediaPropertiesChanged(&TypedEventHandler::<Session, MediaPropertiesChangedEventArgs>::new(move |_, _| {
            c.refresh();
            Ok(())
        }))?;
        let c = self.clone();
        s.PlaybackInfoChanged(&TypedEventHandler::<Session, PlaybackInfoChangedEventArgs>::new(move |_, _| {
            c.refresh();
            Ok(())
        }))?;
        let c = self.clone();
        s.TimelinePropertiesChanged(&TypedEventHandler::<Session, TimelinePropertiesChangedEventArgs>::new(move |_, _| {
            c.refresh();
            Ok(())
        }))?;
        Ok(())
    }

    fn build_track(&self, s: &Session, info: &SessionInfo) -> WinResult<TrackInfo> {
        let props = s.TryGetMediaPropertiesAsync()?.get()?;
        let title = props.Title()?.to_string();
        let artist = props.Artist()?.to_string();
        let album = props.AlbumTitle()?.to_string();
        let (mut position, mut duration) = (0.0, 0.0);
        if let Ok(tl) = s.GetTimelineProperties() {
            let secs = |d: windows::Foundation::TimeSpan| d.Duration as f64 / 1e7;
            let start = tl.StartTime().map(secs).unwrap_or(0.0);
            let end = tl.EndTime().map(secs).unwrap_or(0.0);
            let pos = tl.Position().map(secs).unwrap_or(0.0);
            duration = (end - start).max(0.0);
            position = (pos - start).max(0.0);
        }
        let playing = s
            .GetPlaybackInfo()
            .and_then(|i| i.PlaybackStatus())
            .map(|st| st == Status::Playing)
            .unwrap_or(false);

        // Album art is only re-decoded when the song changes.
        let key = format!("{}|{}|{}|{}", info.app_id, title, artist, album);
        let cached = lock(&self.art_cache).as_ref().filter(|(k, _)| *k == key).map(|(_, a)| a.clone());
        let art = match cached {
            Some(a) => a,
            None => {
                let a = fetch_art(&props);
                *lock(&self.art_cache) = Some((key, a.clone()));
                a
            }
        };
        Ok(TrackInfo { title, artist, album, source: info.app_id.clone(), playing, position, duration, art, stamp: Instant::now() })
    }
}

/// Reads the thumbnail stream and returns 128x128 RGBA, or None on any failure.
fn fetch_art(props: &Props) -> Option<Vec<u8>> {
    let reference = props.Thumbnail().ok()?;
    let stream = reference.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8_000_000 {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    reader.LoadAsync(size).ok()?.get().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    let img = image::load_from_memory(&buf).ok()?;
    Some(img.resize_to_fill(128, 128, image::imageops::FilterType::Triangle).to_rgba8().into_raw())
}

/// Starts the SMTC thread. `hwnd` is the island window (as an integer so it is `Send`).
pub fn spawn(hwnd: isize, shared: Arc<Mutex<MediaShared>>) {
    let r = std::thread::Builder::new().name("smtc".into()).spawn(move || {
        if let Err(e) = run(hwnd, shared) {
            log_line(&format!("SMTC unavailable: {e}"));
        }
        loop {
            std::thread::park(); // keep the thread (and its event handlers) alive
        }
    });
    if let Err(e) = r {
        log_line(&format!("could not start SMTC thread: {e}"));
    }
}

fn run(hwnd: isize, shared: Arc<Mutex<MediaShared>>) -> WinResult<()> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let mgr = Manager::RequestAsync()?.get()?;
    let core = Arc::new(Core {
        mgr: mgr.clone(),
        shared,
        hwnd,
        subscribed: Mutex::new(HashSet::new()),
        art_cache: Mutex::new(None),
    });
    let c = core.clone();
    mgr.SessionsChanged(&TypedEventHandler::<Manager, SessionsChangedEventArgs>::new(move |_, _| {
        c.refresh();
        Ok(())
    }))?;
    let c = core.clone();
    mgr.CurrentSessionChanged(&TypedEventHandler::<Manager, CurrentSessionChangedEventArgs>::new(move |_, _| {
        c.refresh();
        Ok(())
    }))?;
    core.refresh();
    Ok(())
}

fn with_session(shared: &Mutex<MediaShared>, what: &str, f: impl FnOnce(&Session) -> WinResult<()>) {
    let session = lock(shared).session.clone();
    if let Some(s) = session {
        if let Err(e) = f(&s) {
            log_line(&format!("{what} failed: {e}"));
        }
    }
}

/// Toggle play/pause on the active session.
pub fn play_pause(shared: &Mutex<MediaShared>) {
    with_session(shared, "play/pause", |s| s.TryTogglePlayPauseAsync().map(|_| ()));
}
/// Skip to next track.
pub fn next(shared: &Mutex<MediaShared>) {
    with_session(shared, "next", |s| s.TrySkipNextAsync().map(|_| ()));
}
/// Skip to previous track.
pub fn prev(shared: &Mutex<MediaShared>) {
    with_session(shared, "previous", |s| s.TrySkipPreviousAsync().map(|_| ()));
}
/// Seeks the active session to `secs` seconds from the start.
pub fn seek(shared: &Mutex<MediaShared>, secs: f64) {
    with_session(shared, "seek", |s| s.TryChangePlaybackPositionAsync((secs * 1e7) as i64).map(|_| ()));
}

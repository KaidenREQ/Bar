//! System audio: output peak meter (drives the beat detector) and master volume.
//! Uses the default render endpoint; re-acquires it if the device changes or errors.
use island_core::config::log_line;
use std::time::{Duration, Instant};
use windows::core::Result as WinResult;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};

/// Peak meter + volume control for the default output device.
pub struct Audio {
    meter: Option<IAudioMeterInformation>,
    vol: Option<IAudioEndpointVolume>,
    last_try: Instant,
    last_signal: Instant,
}

impl Audio {
    /// Initializes COM on the calling (UI) thread and opens the default device.
    pub fn new() -> Audio {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut a = Audio { meter: None, vol: None, last_try: Instant::now(), last_signal: Instant::now() };
        a.acquire();
        a
    }

    fn acquire(&mut self) {
        self.last_try = Instant::now();
        match Self::open() {
            Ok((m, v)) => {
                self.meter = Some(m);
                self.vol = Some(v);
            }
            Err(e) => {
                log_line(&format!("audio endpoint unavailable: {e}"));
                self.meter = None;
                self.vol = None;
            }
        }
    }

    fn open() -> WinResult<(IAudioMeterInformation, IAudioEndpointVolume)> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let meter = dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)?;
            let vol = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)?;
            Ok((meter, vol))
        }
    }

    /// Current output peak 0..1. Returns 0 when unavailable; retries the device occasionally
    /// (also when silent for 10 s, in case the default output device changed).
    pub fn peak(&mut self) -> f32 {
        let p = match &self.meter {
            Some(m) => unsafe { m.GetPeakValue() }.unwrap_or_else(|_| {
                self.last_try = Instant::now() - Duration::from_secs(60);
                0.0
            }),
            None => 0.0,
        };
        if p > 0.0005 {
            self.last_signal = Instant::now();
        } else if self.last_signal.elapsed() > Duration::from_secs(10) && self.last_try.elapsed() > Duration::from_secs(10) {
            self.acquire();
            self.last_signal = Instant::now();
        } else if self.meter.is_none() && self.last_try.elapsed() > Duration::from_secs(5) {
            self.acquire();
        }
        p.clamp(0.0, 1.0)
    }

    /// Changes master volume by `delta` (0..1 scale). Returns the new level, or None on failure.
    pub fn adjust_volume(&mut self, delta: f32) -> Option<f32> {
        if self.vol.is_none() {
            self.acquire();
        }
        let v = self.vol.as_ref()?;
        unsafe {
            let cur = v.GetMasterVolumeLevelScalar().ok()?;
            let new = (cur + delta).clamp(0.0, 1.0);
            v.SetMasterVolumeLevelScalar(new, std::ptr::null()).ok()?;
            Some(new)
        }
    }
}

//! User configuration (`%APPDATA%\DynamicIsland\config.json`) and logging.
//!
//! Every field is optional in the file; missing keys use defaults. The app
//! re-reads the file about every 2 seconds, so edits apply live.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// (label, hex) palettes shown in the tray menu. No purple, by design.
pub const PET_COLORS: [(&str, &str); 6] = [
    ("Snow", "#F2F2F2"), ("Mint", "#7DFFB2"), ("Sky", "#4CC9F0"),
    ("Sunset", "#FF9F1C"), ("Rose", "#FF5C8A"), ("Gold", "#FFD60A"),
];
pub const ACCENTS: [(&str, &str); 6] = [
    ("Acid Lime", "#C6FF00"), ("Cyan", "#00F0FF"), ("Signal Orange", "#FF5A1F"),
    ("Mint", "#00FF9C"), ("Hot Pink", "#FF2E88"), ("Red", "#FF3B30"),
];

/// All tweakable settings. Sizes are logical pixels (scaled by DPI).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    /// Neon accent (equalizer, progress, play button, rim light).
    pub accent: String,
    /// "cat", "blob" or "ghost".
    pub pet: String,
    pub pet_color: String,
    pub width_collapsed: f32,
    pub height_collapsed: f32,
    pub width_expanded: f32,
    pub height_expanded: f32,
    pub corner_radius: f32,
    /// 0..1: how translucent/glossy the glass is.
    pub glass: f32,
    /// 0..1 drop shadow strength.
    pub shadow: f32,
    /// Gap between the screen top and the pill. 0 = flush, notch style.
    pub top_offset: f32,
    pub spring_stiffness: f32,
    pub spring_damping: f32,
    pub hover_delay_ms: u32,
    pub collapse_delay_ms: u32,
    pub show_pet: bool,
    pub show_date: bool,
    pub show_equalizer: bool,
    pub show_art: bool,
    pub use_24h: bool,
    pub show_seconds: bool,
    pub sleep_after_secs: f32,
    /// Tint the accent with the dominant color of the album art.
    pub accent_from_art: bool,
    /// "" = system beep, "mute" = silent, otherwise a path to a .wav file.
    pub notif_sound: String,
    /// How long a notification stays up (seconds).
    pub notif_secs: f32,
    /// How many logical pixels the pill widens for a notification.
    pub notif_grow: f32,
    /// Notify on charger plug/unplug and low battery.
    pub battery_alerts: bool,
    /// Mouse wheel over the island changes system volume.
    pub scroll_volume: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            accent: "#C6FF00".into(),
            pet: "cat".into(),
            pet_color: "#F2F2F2".into(),
            width_collapsed: 200.0,
            height_collapsed: 36.0,
            width_expanded: 420.0,
            height_expanded: 156.0,
            corner_radius: 26.0,
            glass: 0.6,
            shadow: 0.6,
            top_offset: 0.0,
            spring_stiffness: 320.0,
            spring_damping: 23.0,
            hover_delay_ms: 120,
            collapse_delay_ms: 350,
            show_pet: true,
            show_date: true,
            show_equalizer: true,
            show_art: true,
            use_24h: true,
            show_seconds: false,
            sleep_after_secs: 45.0,
            accent_from_art: true,
            notif_sound: String::new(),
            notif_secs: 5.0,
            notif_grow: 70.0,
            battery_alerts: true,
            scroll_volume: true,
        }
    }
}

/// Parses `#RRGGBB` (the `#` is optional).
pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

impl Config {
    pub fn accent_rgb(&self) -> [u8; 3] {
        parse_hex(&self.accent).unwrap_or([198, 255, 0])
    }
    /// Clamps values so a bad config can never break the layout.
    pub fn sanitize(&mut self) {
        self.width_collapsed = self.width_collapsed.clamp(120.0, 400.0);
        self.height_collapsed = self.height_collapsed.clamp(24.0, 80.0);
        self.notif_grow = self.notif_grow.clamp(0.0, 120.0);
        self.notif_secs = self.notif_secs.clamp(1.0, 60.0);
        self.width_expanded = self.width_expanded.clamp(320.0, 700.0).max(self.width_collapsed + self.notif_grow + 20.0);
        self.height_expanded = self.height_expanded.clamp(140.0, 320.0).max(self.height_collapsed + 40.0);
        self.corner_radius = self.corner_radius.clamp(8.0, 60.0);
        self.glass = self.glass.clamp(0.0, 1.0);
        self.shadow = self.shadow.clamp(0.0, 1.0);
        self.top_offset = self.top_offset.clamp(0.0, 200.0);
        self.spring_stiffness = self.spring_stiffness.clamp(80.0, 900.0);
        self.spring_damping = self.spring_damping.clamp(8.0, 70.0);
        self.hover_delay_ms = self.hover_delay_ms.clamp(10, 2000);
        self.collapse_delay_ms = self.collapse_delay_ms.clamp(10, 5000);
        self.sleep_after_secs = self.sleep_after_secs.clamp(5.0, 3600.0);
    }
}

/// `%APPDATA%\DynamicIsland` (falls back to the working directory).
pub fn config_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|p| PathBuf::from(p).join("DynamicIsland"))
        .unwrap_or_else(|| PathBuf::from("."))
}
pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

/// Loads the config; writes defaults if missing; never fails (logs and uses defaults).
pub fn load() -> Config {
    let path = config_path();
    let mut cfg = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Config>(&text).unwrap_or_else(|e| {
            log_line(&format!("config parse error, using defaults: {e}"));
            Config::default()
        }),
        Err(_) => {
            let c = Config::default();
            if let Err(e) = c.save() {
                log_line(&format!("could not write default config: {e}"));
            }
            c
        }
    };
    cfg.sanitize();
    cfg
}

impl Config {
    /// Writes the config as pretty JSON.
    pub fn save(&self) -> Result<(), String> {
        std::fs::create_dir_all(config_dir()).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(config_path(), text).map_err(|e| e.to_string())
    }
}

/// Appends a line to `island.log` (best effort, never panics).
pub fn log_line(msg: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(config_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config_dir().join("island.log")) {
        let _ = writeln!(f, "{msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex() {
        assert_eq!(parse_hex("#C6FF00"), Some([198, 255, 0]));
        assert_eq!(parse_hex("zzz"), None);
    }
    #[test]
    fn sanitize_clamps() {
        let mut c = Config { width_expanded: 10.0, glass: 9.0, ..Config::default() };
        c.sanitize();
        assert!(c.width_expanded >= c.width_collapsed + 40.0);
        assert_eq!(c.glass, 1.0);
    }
    #[test]
    fn partial_json_uses_defaults() {
        let c: Config = serde_json::from_str(r##"{"accent":"#00F0FF"}"##).unwrap();
        assert_eq!(c.accent, "#00F0FF");
        assert_eq!(c.height_collapsed, 36.0);
    }
}

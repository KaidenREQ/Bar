//! Real registry implementation of `RunKey` (HKCU Run key).
use island_core::autostart::RunKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

const RUN_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// Reads/writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub struct WinRunKey;

impl RunKey for WinRunKey {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN_PATH, KEY_READ)
            .map_err(|e| e.to_string())?;
        match key.get_value::<String, _>(name) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN_PATH, KEY_SET_VALUE)
            .map_err(|e| e.to_string())?;
        key.set_value(name, &value).map_err(|e| e.to_string())
    }
    fn delete(&mut self, name: &str) -> Result<(), String> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN_PATH, KEY_SET_VALUE)
            .map_err(|e| e.to_string())?;
        match key.delete_value(name) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

//! "Start with Windows" logic behind a trait so tests never touch the registry.
//! The real implementation (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`)
//! lives in `winreg_key.rs` in the binary.

/// Registry Run-key abstraction.
pub trait RunKey {
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&mut self, name: &str, value: &str) -> Result<(), String>;
    fn delete(&mut self, name: &str) -> Result<(), String>;
}

/// Enables/disables autostart for one executable.
pub struct Autostart<R: RunKey> {
    reg: R,
    name: String,
    command: String,
}

impl<R: RunKey> Autostart<R> {
    /// `exe` is the full path; it is stored quoted.
    pub fn new(reg: R, name: &str, exe: &str) -> Self {
        Self { reg, name: name.into(), command: format!("\"{exe}\"") }
    }
    /// True when the value exists and points at this executable.
    pub fn is_enabled(&self) -> Result<bool, String> {
        Ok(self.reg.get(&self.name)?.as_deref() == Some(self.command.as_str()))
    }
    pub fn enable(&mut self) -> Result<(), String> {
        self.reg.set(&self.name, &self.command)
    }
    pub fn disable(&mut self) -> Result<(), String> {
        self.reg.delete(&self.name)
    }
    /// Flips the state and returns the new one.
    pub fn toggle(&mut self) -> Result<bool, String> {
        if self.is_enabled()? {
            self.disable()?;
            Ok(false)
        } else {
            self.enable()?;
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Mem(HashMap<String, String>, bool);
    impl RunKey for Mem {
        fn get(&self, n: &str) -> Result<Option<String>, String> {
            Ok(self.0.get(n).cloned())
        }
        fn set(&mut self, n: &str, v: &str) -> Result<(), String> {
            if self.1 { return Err("denied".into()); }
            self.0.insert(n.into(), v.into());
            Ok(())
        }
        fn delete(&mut self, n: &str) -> Result<(), String> {
            self.0.remove(n);
            Ok(())
        }
    }

    #[test]
    fn toggles() {
        let mut a = Autostart::new(Mem::default(), "Island", "C:\\x\\island.exe");
        assert!(!a.is_enabled().unwrap());
        assert!(a.toggle().unwrap());
        assert!(a.is_enabled().unwrap());
        assert!(!a.toggle().unwrap());
        assert!(!a.is_enabled().unwrap());
    }
    #[test]
    fn stale_path_counts_as_disabled() {
        let mut m = Mem::default();
        m.0.insert("Island".into(), "\"C:\\old.exe\"".into());
        let a = Autostart::new(m, "Island", "C:\\new.exe");
        assert!(!a.is_enabled().unwrap());
    }
    #[test]
    fn write_failure_is_an_error_not_a_panic() {
        let mut a = Autostart::new(Mem(HashMap::new(), true), "Island", "C:\\x.exe");
        assert!(a.toggle().is_err());
    }
}

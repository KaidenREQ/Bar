//! Battery / charger alert logic. Pure: the app feeds it `GetSystemPowerStatus` values.

/// Remembers the previous state so alerts fire once per change.
#[derive(Default, Debug)]
pub struct BatteryWatcher {
    last_ac: Option<bool>,
    low_notified: bool,
}

impl BatteryWatcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a message when the charger state changes or the battery drops to 20% or less.
    /// The first call only records the baseline. Desktops (`has_battery == false`) never alert.
    pub fn update(&mut self, has_battery: bool, ac: bool, percent: u8) -> Option<String> {
        if !has_battery {
            return None;
        }
        let known = percent <= 100;
        let mut msg = None;
        if let Some(prev) = self.last_ac {
            if prev != ac {
                msg = Some(if ac {
                    if known { format!("Charger connected · {percent}%") } else { "Charger connected".into() }
                } else if known {
                    format!("On battery · {percent}%")
                } else {
                    "On battery".into()
                });
            }
        }
        self.last_ac = Some(ac);
        if ac || (known && percent >= 30) {
            self.low_notified = false;
        } else if known && percent <= 20 && !self.low_notified {
            self.low_notified = true;
            msg = Some(format!("Battery low · {percent}%"));
        }
        msg
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_call_is_baseline() {
        let mut w = BatteryWatcher::new();
        assert_eq!(w.update(true, true, 80), None);
    }
    #[test]
    fn plug_and_unplug() {
        let mut w = BatteryWatcher::new();
        w.update(true, false, 80);
        assert_eq!(w.update(true, true, 81).unwrap(), "Charger connected · 81%");
        assert_eq!(w.update(true, false, 81).unwrap(), "On battery · 81%");
        assert_eq!(w.update(true, false, 80), None);
    }
    #[test]
    fn low_alert_once_and_rearms() {
        let mut w = BatteryWatcher::new();
        w.update(true, false, 50);
        assert_eq!(w.update(true, false, 20).unwrap(), "Battery low · 20%");
        assert_eq!(w.update(true, false, 19), None);
        w.update(true, false, 35);
        assert!(w.update(true, false, 15).is_some());
    }
    #[test]
    fn desktop_never_alerts() {
        let mut w = BatteryWatcher::new();
        w.update(false, true, 255);
        assert_eq!(w.update(false, false, 255), None);
    }
}

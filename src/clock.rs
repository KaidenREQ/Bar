//! Time and date formatting. Pure functions, no OS calls.

/// A broken-down local time (filled from `GetLocalTime` in the app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    /// 0 = Sunday.
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Formats the clock, e.g. `21:05`, `21:05:09`, `9:05 PM`.
pub fn format_time(t: &LocalTime, use_24h: bool, show_seconds: bool) -> String {
    let mut s = if use_24h {
        format!("{:02}:{:02}", t.hour, t.minute)
    } else {
        let h = match t.hour % 12 {
            0 => 12,
            h => h,
        };
        format!("{}:{:02}", h, t.minute)
    };
    if show_seconds {
        s.push_str(&format!(":{:02}", t.second));
    }
    if !use_24h {
        s.push_str(if t.hour >= 12 { " PM" } else { " AM" });
    }
    s
}

/// Formats the date, e.g. `Sun 06 Dec`.
pub fn format_date(t: &LocalTime) -> String {
    format!(
        "{} {:02} {}",
        DAYS[(t.weekday % 7) as usize],
        t.day,
        MONTHS[((t.month.max(1) - 1) % 12) as usize]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(h: u8, m: u8, s: u8) -> LocalTime {
        LocalTime { year: 2026, month: 12, day: 6, weekday: 0, hour: h, minute: m, second: s }
    }
    #[test]
    fn h24() {
        assert_eq!(format_time(&t(7, 5, 9), true, false), "07:05");
        assert_eq!(format_time(&t(21, 5, 9), true, true), "21:05:09");
    }
    #[test]
    fn h12() {
        assert_eq!(format_time(&t(0, 5, 0), false, false), "12:05 AM");
        assert_eq!(format_time(&t(12, 0, 0), false, false), "12:00 PM");
        assert_eq!(format_time(&t(21, 5, 9), false, true), "9:05:09 PM");
    }
    #[test]
    fn date() {
        assert_eq!(format_date(&t(1, 1, 1)), "Sun 06 Dec");
    }
}

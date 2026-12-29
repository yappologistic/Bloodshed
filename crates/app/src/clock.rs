//! Wall time and the words for it.

use std::time::{SystemTime, UNIX_EPOCH};

pub fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// `1:02:09`, `2:09`, with tenths while `tenths` is set.
pub fn span(ms: u64, tenths: bool) -> String {
    let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
    let mut out = if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") };
    if tenths {
        out.push_str(&format!(".{}", ms / 100 % 10));
    }
    out
}

pub fn ago(then: u64, now: u64) -> String {
    let s = now.saturating_sub(then) / 1000;
    match s {
        0..60 => "Just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86_400 => plural(s / 3600, "hour"),
        _ => plural(s / 86_400, "day"),
    }
}
fn plural(n: u64, unit: &str) -> String {
    if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") }
}

/// Reads `5`, `5m`, `1h30`, `90s`, `10:30` or `1h 5m tea` into milliseconds and a label.
/// A bare number is minutes.
pub fn read_timer(text: &str) -> Option<(u64, String)> {
    let mut rest = text.trim();
    let mut ms: u64 = 0;
    let mut last = 0u64;
    let mut any = false;
    loop {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 || digits > 6 {
            break;
        }
        let n: u64 = rest[..digits].parse().ok()?;
        let after = &rest[digits..];
        if !any && let Some(clock) = after.strip_prefix(':') {
            let d = clock.len() - clock.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            if d == 0 || d > 2 {
                return None;
            }
            ms = (n * 60 + clock[..d].parse::<u64>().ok()?) * 1000;
            (rest, any) = (&clock[d..], true);
            break;
        }
        let word: String = after.trim_start().chars().take_while(|c| c.is_alphabetic()).collect();
        let (unit, used) = match word.to_lowercase().as_str() {
            "h" | "hr" | "hour" | "hours" => (3_600_000, true),
            "m" | "min" | "mins" | "minute" | "minutes" => (60_000, true),
            "s" | "sec" | "secs" | "second" | "seconds" => (1000, true),
            // After `1h`, a bare number is the next unit down.
            _ => (if last > 0 { (last / 60).max(1000) } else { 60_000 }, false),
        };
        ms += n * unit;
        (last, any) = (unit, true);
        rest = if used { after.trim_start()[word.len()..].trim_start() } else { after.trim_start() };
        if !used {
            break;
        }
    }
    (any && ms > 0 && ms <= 100 * 3_600_000).then(|| (ms, rest.trim().to_owned()))
}

/// The local date and hour, for what only shows itself on some nights.
pub fn tonight() -> bloodshed_forge::omens::Now {
    let unix = unix_ms() as i64 / 1000;
    let t = rune::LocalTime::at(unix * 1000);
    let days = (unix + i64::from(t.offset)).div_euclid(86_400);
    // The first of January 1970 was a Thursday.
    bloodshed_forge::omens::Now {
        unix,
        hour: t.hour,
        minute: t.minute,
        day: t.day,
        weekday: (days + 4).rem_euclid(7) as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers_read_the_way_people_write_them() {
        for (text, ms, label) in [
            ("5", 300_000, ""),
            ("90s", 90_000, ""),
            ("1h30", 5_400_000, ""),
            ("10:30", 630_000, ""),
            ("1h 5m tea", 3_900_000, "tea"),
            ("25 min focus", 1_500_000, "focus"),
            ("5 eggs", 300_000, "eggs"),
        ] {
            assert_eq!(read_timer(text), Some((ms, label.into())), "{text}");
        }
        for bad in ["", "tea", "0", "9999999", "5:"] {
            assert_eq!(read_timer(bad), None, "{bad}");
        }
    }

    #[test]
    fn spans_and_ages() {
        assert_eq!(span(3_729_400, false), "1:02:09");
        assert_eq!(span(129_400, true), "2:09.4");
        assert_eq!(ago(0, 59_000), "Just now");
        assert_eq!(ago(0, 7_200_000), "2 hours ago");
    }
}

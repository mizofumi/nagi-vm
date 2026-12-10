use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Formats the current local time with zero external chrono dependency, supporting
/// standard specifiers (`%Y`, `%m`, `%d`, `%H`, `%M`, `%S`, `%a` -> Japanese weekday).
pub fn format_local_now(pattern: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::localtime_r(&secs, &mut tm);
    }

    let year = tm.tm_year + 1900;
    let month = tm.tm_mon + 1;
    let day = tm.tm_mday;
    let hour = tm.tm_hour;
    let min = tm.tm_min;
    let sec = tm.tm_sec;
    let wday_ja = match tm.tm_wday {
        0 => "日",
        1 => "月",
        2 => "火",
        3 => "水",
        4 => "木",
        5 => "金",
        _ => "土",
    };

    pattern
        .replace("%Y", &format!("{year:04}"))
        .replace("%m", &format!("{month:02}"))
        .replace("%d", &format!("{day:02}"))
        .replace("%H", &format!("{hour:02}"))
        .replace("%M", &format!("{min:02}"))
        .replace("%S", &format!("{sec:02}"))
        .replace("%a", wday_ja)
}

/// Computes exact sleep duration until the next clock boundary so the compositor
/// wakes once per minute (when `show_seconds == false`) instead of every second.
pub fn duration_until_next_clock_tick(show_seconds: bool) -> Duration {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let subsec_nanos = now.subsec_nanos();
    if show_seconds {
        let rem_ms = 1000_u64.saturating_sub((subsec_nanos / 1_000_000) as u64);
        Duration::from_millis(rem_ms.max(50))
    } else {
        let secs_in_min = now.as_secs() % 60;
        let whole_secs_left = 59_u64.saturating_sub(secs_in_min);
        let rem_ms = 1000_u64.saturating_sub((subsec_nanos / 1_000_000) as u64);
        Duration::from_secs(whole_secs_left) + Duration::from_millis(rem_ms.max(50))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formatter_outputs_valid_string() {
        let out = format_local_now("%Y-%m-%d (%a) %H:%M");
        assert!(out.len() >= 16);
        assert!(out.contains(':'));
    }
}

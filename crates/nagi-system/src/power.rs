use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatteryStatus {
    pub present: bool,
    pub percent: u8,
    pub charging: bool,
    pub ac_online: bool,
    /// Rounded to 0.1W precision so minor sysfs micro-fluctuations don't trigger unnecessary redraws.
    pub watts_tenths: Option<u16>,
}

impl BatteryStatus {
    pub fn watts(&self) -> Option<f32> {
        self.watts_tenths.map(|t| t as f32 / 10.0)
    }
}

/// Zero-fork battery & AC power reader directly from `/sys/class/power_supply`.
pub fn read_battery_status() -> BatteryStatus {
    let base = Path::new("/sys/class/power_supply");
    let Ok(entries) = fs::read_dir(base) else {
        return BatteryStatus::default();
    };

    let mut present = false;
    let mut cap_sum: u32 = 0;
    let mut cap_count: u32 = 0;
    let mut charging = false;
    let mut ac_online = false;
    let mut total_microwatts: u64 = 0;

    for entry in entries.flatten() {
        let dir = entry.path();
        let kind = read_trimmed(&dir.join("type")).unwrap_or_default();
        if kind.eq_ignore_ascii_case("Mains") || kind.eq_ignore_ascii_case("USB") {
            if read_trimmed(&dir.join("online")).as_deref() == Some("1") {
                ac_online = true;
            }
            continue;
        }
        if !kind.eq_ignore_ascii_case("Battery") {
            continue;
        }
        // Skip peripheral HID batteries (mouse/keyboard) when reading system battery
        if read_trimmed(&dir.join("scope"))
            .map(|s| s.eq_ignore_ascii_case("Device"))
            .unwrap_or(false)
        {
            continue;
        }

        if let Some(cap) = read_u64(&dir.join("capacity")) {
            present = true;
            cap_sum += (cap.min(100)) as u32;
            cap_count += 1;
        }
        if let Some(st) = read_trimmed(&dir.join("status"))
            && st.eq_ignore_ascii_case("Charging")
        {
            charging = true;
        }
        if let Some(pw) = read_u64(&dir.join("power_now")) {
            total_microwatts += pw;
        } else if let (Some(cur), Some(volt)) = (
            read_u64(&dir.join("current_now")),
            read_u64(&dir.join("voltage_now")),
        ) {
            total_microwatts += (cur as u128 * volt as u128 / 1_000_000) as u64;
        }
    }

    let percent = if cap_count > 0 {
        (cap_sum / cap_count) as u8
    } else {
        100
    };
    let watts_tenths = if total_microwatts > 0 {
        Some(((total_microwatts as f64 / 100_000.0).round() as u16).max(1))
    } else {
        None
    };

    BatteryStatus {
        present,
        percent,
        charging,
        ac_online,
        watts_tenths,
    }
}

fn read_trimmed(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trimmed(path)?.parse::<u64>().ok()
}

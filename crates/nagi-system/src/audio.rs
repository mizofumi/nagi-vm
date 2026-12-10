use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioStatus {
    pub percent: u8,
    pub muted: bool,
}

impl Default for AudioStatus {
    fn default() -> Self {
        Self {
            percent: 50,
            muted: false,
        }
    }
}

pub fn read_audio() -> AudioStatus {
    // Primary: PipeWire wpctl (`Volume: 0.45` or `Volume: 0.45 [MUTED]`)
    if let Ok(out) = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        return parse_wpctl_volume(&text);
    }

    // Fallback: PulseAudio pactl
    if let Ok(out) = Command::new("pactl")
        .args(["get-sink-volume", "@DEFAULT_SINK@"])
        .output()
        && out.status.success()
    {
        let vol_txt = String::from_utf8_lossy(&out.stdout);
        let percent = vol_txt
            .split_whitespace()
            .find_map(|tok| tok.strip_suffix('%')?.parse::<u16>().ok())
            .unwrap_or(50)
            .min(150) as u8;
        let muted = Command::new("pactl")
            .args(["get-sink-mute", "@DEFAULT_SINK@"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("yes"))
            .unwrap_or(false);
        return AudioStatus { percent, muted };
    }

    AudioStatus::default()
}

pub fn set_volume_percent(pct: i32) -> AudioStatus {
    let clamped = pct.clamp(0, 100);
    let ok = Command::new("wpctl")
        .args([
            "set-volume",
            "@DEFAULT_AUDIO_SINK@",
            &format!("{:.2}", clamped as f32 / 100.0),
        ])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !ok {
        let _ = Command::new("pactl")
            .args(["set-sink-volume", "@DEFAULT_SINK@", &format!("{clamped}%")])
            .status();
    }
    read_audio()
}

pub fn adjust_volume_percent(delta: i32) -> AudioStatus {
    let cur = read_audio();
    set_volume_percent(cur.percent as i32 + delta)
}

pub fn toggle_mute() -> AudioStatus {
    let ok = Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        let _ = Command::new("pactl")
            .args(["set-sink-mute", "@DEFAULT_SINK@", "toggle"])
            .status();
    }
    read_audio()
}

pub fn parse_wpctl_volume(text: &str) -> AudioStatus {
    let muted = text.contains("MUTED");
    let val = text
        .split_whitespace()
        .find_map(|tok| tok.trim_end_matches(']').parse::<f32>().ok())
        .unwrap_or(0.5);
    let percent = (val * 100.0).round().clamp(0.0, 150.0) as u8;
    AudioStatus { percent, muted }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl_output() {
        assert_eq!(
            parse_wpctl_volume("Volume: 0.65\n"),
            AudioStatus {
                percent: 65,
                muted: false
            }
        );
        assert_eq!(
            parse_wpctl_volume("Volume: 0.40 [MUTED]\n"),
            AudioStatus {
                percent: 40,
                muted: true
            }
        );
    }
}

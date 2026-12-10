use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiStatus {
    pub enabled: bool,
    pub connected: bool,
    pub ssid: Option<String>,
    pub signal: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal: u8,
    pub security: String,
    pub active: bool,
}

pub fn read_wifi_summary() -> WifiStatus {
    let enabled = Command::new("nmcli")
        .args(["radio", "wifi"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
        .unwrap_or(false);

    if !enabled {
        return WifiStatus {
            enabled: false,
            connected: false,
            ssid: None,
            signal: 0,
        };
    }

    if let Ok(out) = Command::new("nmcli")
        .args(["-t", "-f", "ACTIVE,SSID,SIGNAL", "dev", "wifi"])
        .output()
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("yes:")
                && let Some((ssid, sig_str)) = rest.rsplit_once(':')
            {
                let signal = sig_str.parse::<u8>().unwrap_or(80);
                return WifiStatus {
                    enabled: true,
                    connected: true,
                    ssid: Some(ssid.replace("\\:", ":")),
                    signal,
                };
            }
        }
    }

    WifiStatus {
        enabled: true,
        connected: false,
        ssid: None,
        signal: 0,
    }
}

pub fn set_wifi_enabled(enable: bool) -> bool {
    let arg = if enable { "on" } else { "off" };
    Command::new("nmcli")
        .args(["radio", "wifi", arg])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn scan_wifi_networks(rescan: bool) -> Vec<WifiNetwork> {
    let mut args = vec!["-t", "-f", "ACTIVE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list"];
    if rescan {
        args.extend(["--rescan", "yes"]);
    } else {
        args.extend(["--rescan", "no"]);
    }
    let Ok(out) = Command::new("nmcli").args(&args).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }

    let mut list: Vec<WifiNetwork> = Vec::new();
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let parts: Vec<&str> = line.splitn(4, ':').collect();
        if parts.len() < 4 {
            continue;
        }
        let active = parts[0] == "yes";
        let ssid = parts[1].replace("\\:", ":").trim().to_string();
        if ssid.is_empty() {
            continue;
        }
        let signal = parts[2].parse::<u8>().unwrap_or(0);
        let security = parts[3].trim().to_string();
        if let Some(existing) = list.iter_mut().find(|n| n.ssid == ssid) {
            existing.active |= active;
            existing.signal = existing.signal.max(signal);
        } else {
            list.push(WifiNetwork {
                ssid,
                signal,
                security,
                active,
            });
        }
    }
    list.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| b.signal.cmp(&a.signal)));
    list
}

pub fn connect_wifi(ssid: &str, password: Option<&str>) -> Result<String, String> {
    let mut args = vec!["dev", "wifi", "connect", ssid];
    let pw_owned;
    if let Some(pw) = password.filter(|p| !p.trim().is_empty()) {
        pw_owned = pw.to_string();
        args.push("password");
        args.push(&pw_owned);
    }
    let out = Command::new("nmcli")
        .args(&args)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(if err.is_empty() { stdout } else { err })
    }
}

pub fn disconnect_wifi(ssid: &str) -> bool {
    Command::new("nmcli")
        .args(["connection", "down", ssid])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

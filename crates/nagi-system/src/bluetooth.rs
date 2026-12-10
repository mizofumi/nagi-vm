use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothStatus {
    pub enabled: bool,
    pub connected_devices: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothDevice {
    pub mac: String,
    pub name: String,
    pub connected: bool,
    pub paired: bool,
}

pub fn read_bluetooth_summary() -> BluetoothStatus {
    let Ok(show_out) = Command::new("bluetoothctl").arg("show").output() else {
        return BluetoothStatus::default();
    };
    if !show_out.status.success() {
        return BluetoothStatus::default();
    }
    let show_text = String::from_utf8_lossy(&show_out.stdout);
    let enabled = show_text.lines().any(|l| l.trim() == "Powered: yes");
    if !enabled {
        return BluetoothStatus {
            enabled: false,
            connected_devices: Vec::new(),
        };
    }

    let mut connected_devices = Vec::new();
    if let Ok(conn_out) = Command::new("bluetoothctl")
        .args(["devices", "Connected"])
        .output()
        && conn_out.status.success()
    {
        for line in String::from_utf8_lossy(&conn_out.stdout).lines() {
            // Format: `Device AA:BB:CC:DD:EE:FF Headphones`
            let mut parts = line.splitn(3, ' ');
            let _ = parts.next();
            let _ = parts.next();
            if let Some(name) = parts.next() {
                connected_devices.push(name.trim().to_string());
            }
        }
    }

    BluetoothStatus {
        enabled,
        connected_devices,
    }
}

pub fn set_bluetooth_enabled(enable: bool) -> bool {
    if enable {
        let _ = Command::new("rfkill").args(["unblock", "bluetooth"]).status();
    }
    let arg = if enable { "on" } else { "off" };
    Command::new("bluetoothctl")
        .args(["power", arg])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn list_bluetooth_devices() -> Vec<BluetoothDevice> {
    let paired_macs = query_device_macs(&["devices", "Paired"]);
    let connected_macs = query_device_macs(&["devices", "Connected"]);

    let Ok(out) = Command::new("bluetoothctl").arg("devices").output() else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut parts = line.splitn(3, ' ');
        if parts.next() != Some("Device") {
            continue;
        }
        let Some(mac) = parts.next().map(str::to_string) else {
            continue;
        };
        let name = parts.next().unwrap_or(&mac).trim().to_string();
        let connected = connected_macs.iter().any(|m| m == &mac);
        let paired = paired_macs.iter().any(|m| m == &mac);
        list.push(BluetoothDevice {
            mac,
            name,
            connected,
            paired,
        });
    }
    list.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| a.name.cmp(&b.name))
    });
    list
}

pub fn connect_bluetooth_device(mac: &str) -> Result<String, String> {
    let out = Command::new("bluetoothctl")
        .args(["connect", mac])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub fn disconnect_bluetooth_device(mac: &str) -> bool {
    Command::new("bluetoothctl")
        .args(["disconnect", mac])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn trigger_bluetooth_scan_brief() {
    let _ = Command::new("bluetoothctl")
        .args(["--timeout", "4", "scan", "on"])
        .spawn();
}

fn query_device_macs(args: &[&str]) -> Vec<String> {
    let Ok(out) = Command::new("bluetoothctl").args(args).output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            if parts.next() == Some("Device") {
                parts.next().map(str::to_string)
            } else {
                None
            }
        })
        .collect()
}

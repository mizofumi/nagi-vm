pub mod audio;
pub mod backlight;
pub mod bluetooth;
pub mod clock;
pub mod network;
pub mod power;
pub mod tray;

use std::time::Instant;

use audio::AudioStatus;
use backlight::BacklightStatus;
use bluetooth::BluetoothStatus;
use network::WifiStatus;
use power::BatteryStatus;
use tray::{SniTrayHost, TrayItem};

/// Aggregated snapshot of all top-right indicator metrics.
/// Compare equality to determine whether the indicator texture actually needs re-rendering.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemSnapshot {
    pub clock_text: String,
    pub battery: BatteryStatus,
    pub backlight: BacklightStatus,
    pub audio: AudioStatus,
    pub wifi: WifiStatus,
    pub bluetooth: BluetoothStatus,
    pub tray_items: Vec<TrayItem>,
}

pub struct SystemMonitor {
    snapshot: SystemSnapshot,
    last_slow_poll: Option<Instant>,
    tray_host: SniTrayHost,
}

impl Default for SystemMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemMonitor {
    pub fn new() -> Self {
        let tray_host = SniTrayHost::spawn();
        let mut mon = Self {
            snapshot: SystemSnapshot::default(),
            last_slow_poll: None,
            tray_host,
        };
        mon.refresh_all("%m/%d %H:%M");
        mon
    }

    pub fn snapshot(&self) -> &SystemSnapshot {
        &self.snapshot
    }

    pub fn tray_host(&self) -> &SniTrayHost {
        &self.tray_host
    }

    /// Updates clock text only (zero process spawns); returns `true` if visible text changed.
    pub fn refresh_clock(&mut self, fmt: &str) -> bool {
        let next = clock::format_local_now(fmt);
        if self.snapshot.clock_text != next {
            self.snapshot.clock_text = next;
            true
        } else {
            false
        }
    }

    /// Refreshes all hardware indicators; returns `true` if any visible field changed.
    pub fn refresh_all(&mut self, clock_fmt: &str) -> bool {
        let prev = self.snapshot.clone();
        self.snapshot.clock_text = clock::format_local_now(clock_fmt);
        self.snapshot.battery = power::read_battery_status();
        self.snapshot.backlight = backlight::read_backlight();
        self.snapshot.audio = audio::read_audio();
        self.snapshot.wifi = network::read_wifi_summary();
        self.snapshot.bluetooth = bluetooth::read_bluetooth_summary();
        self.snapshot.tray_items = self.tray_host.items();
        self.last_slow_poll = Some(Instant::now());
        self.snapshot != prev
    }

    /// Fast refresh after user adjusts audio/brightness/radio without re-polling everything.
    pub fn refresh_fast(&mut self, clock_fmt: &str) -> bool {
        let prev = self.snapshot.clone();
        self.snapshot.clock_text = clock::format_local_now(clock_fmt);
        self.snapshot.battery = power::read_battery_status();
        self.snapshot.backlight = backlight::read_backlight();
        self.snapshot.audio = audio::read_audio();
        self.snapshot.tray_items = self.tray_host.items();
        self.snapshot != prev
    }

    pub fn on_ac_power(&self) -> bool {
        self.snapshot.battery.ac_online || self.snapshot.battery.charging
    }
}

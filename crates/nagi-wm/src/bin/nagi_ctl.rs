use std::env;

use anyhow::Result;
use nagi_core::{IpcClient, IpcRequest, IpcResponse, WallpaperMode};

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_help();
        return Ok(());
    }

    let client = IpcClient::default();
    let req = match args[0].as_str() {
        "ping" => IpcRequest::Ping,
        "status" => IpcRequest::GetStatus,
        "reload" => IpcRequest::ReloadConfig,
        "theme" => {
            let slug = args.get(1).cloned().unwrap_or_else(|| "nagi-dark".into());
            IpcRequest::SetThemeSlug(slug)
        }
        "wallpaper" => {
            let arg = args.get(1).map(|s| s.as_str()).unwrap_or("gradient");
            match arg {
                "gradient" => IpcRequest::SetWallpaper {
                    path: None,
                    mode: WallpaperMode::Gradient,
                },
                "solid" => IpcRequest::SetWallpaper {
                    path: None,
                    mode: WallpaperMode::Solid,
                },
                path => IpcRequest::SetWallpaper {
                    path: Some(path.to_string()),
                    mode: WallpaperMode::Cover,
                },
            }
        }
        "volume" => {
            let val = args.get(1).map(|s| s.as_str()).unwrap_or("0");
            if val == "mute" || val == "toggle-mute" {
                IpcRequest::ToggleMute
            } else if val.starts_with('+') || val.starts_with('-') {
                IpcRequest::AdjustVolume(val.parse().unwrap_or(0))
            } else {
                IpcRequest::SetVolume(val.parse().unwrap_or(50))
            }
        }
        "brightness" => {
            let val = args.get(1).map(|s| s.as_str()).unwrap_or("+0");
            if val.starts_with('+') || val.starts_with('-') {
                IpcRequest::AdjustBrightness(val.parse().unwrap_or(0))
            } else {
                IpcRequest::SetBrightness(val.parse().unwrap_or(80))
            }
        }
        "wifi" => {
            let on = matches!(
                args.get(1).map(|s| s.as_str()),
                Some("on" | "1" | "true" | "enable")
            );
            IpcRequest::SetWifiEnabled(on)
        }
        "bluetooth" => {
            let on = matches!(
                args.get(1).map(|s| s.as_str()),
                Some("on" | "1" | "true" | "enable")
            );
            IpcRequest::SetBluetoothEnabled(on)
        }
        "exec" => {
            let cmd = args[1..].join(" ");
            IpcRequest::LaunchCommand(cmd)
        }
        "screenshot" => {
            let out = args
                .get(1)
                .cloned()
                .unwrap_or_else(|| "nagi-screenshot.png".into());
            IpcRequest::SaveScreenshot(out)
        }
        "quit" => IpcRequest::Quit,
        other => {
            eprintln!("Unknown subcommand '{other}'. Run `nagi-ctl --help`.");
            std::process::exit(2);
        }
    };

    match client.send(&req)? {
        IpcResponse::Ok { message } => println!("{message}"),
        IpcResponse::Status { snapshot } => {
            println!("{}", serde_json::to_string_pretty(&snapshot)?);
        }
        IpcResponse::Error { message } => {
            eprintln!("error: {message}");
            std::process::exit(1);
        }
    }

    Ok(())
}

fn print_help() {
    println!(
        "\
nagi-ctl — Command-line controller for Nagi WM

USAGE:
    nagi-ctl <COMMAND> [ARGS]

COMMANDS:
    status                     Print JSON status of Nagi WM & hardware indicators
    reload                     Reload ~/.config/nagi/config.toml & .desktop apps
    theme <SLUG>               Switch active theme (nagi-dark, sumi, matcha, yozakura, kori, washi, ...)
    wallpaper <PATH|gradient>  Change desktop wallpaper live
    volume <N|+N|-N|mute>      Set/adjust audio volume or toggle mute
    brightness <N|+N|-N>       Set/adjust screen backlight
    wifi <on|off>              Enable or disable WiFi radio
    bluetooth <on|off>         Enable or disable Bluetooth radio
    exec <CMD...>              Spawn a command inside Nagi WM's session
    screenshot <PATH>          Save a PNG screenshot of the compositor output
    quit                       Gracefully exit Nagi WM"
    );
}

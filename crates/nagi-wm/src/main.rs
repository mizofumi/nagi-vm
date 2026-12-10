mod backend_udev;
mod backend_winit;
mod cursor;
mod handlers;
mod input;
mod render;
mod state;

use std::env;

use anyhow::Result;
use tracing_subscriber::EnvFilter;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BackendChoice {
    Auto,
    Tty,
    Winit,
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let mut choice = BackendChoice::Auto;
    let mut open_demo_menu = false;
    let mut screenshot_path: Option<String> = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tty" | "--udev" => choice = BackendChoice::Tty,
            "--winit" | "--nested" => choice = BackendChoice::Winit,
            "--demo-menu" => open_demo_menu = true,
            "--screenshot" => screenshot_path = args.next(),
            "-h" | "--help" => {
                print_help();
                return Ok(());
            }
            "-V" | "--version" => {
                println!("nagi-wm {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            other => {
                eprintln!("Unknown option '{other}'. Run `nagi-wm --help` for usage.");
                std::process::exit(2);
            }
        }
    }

    let resolved = match choice {
        BackendChoice::Tty => BackendChoice::Tty,
        BackendChoice::Winit => BackendChoice::Winit,
        BackendChoice::Auto => {
            if env::var_os("WAYLAND_DISPLAY").is_some() || env::var_os("DISPLAY").is_some() {
                BackendChoice::Winit
            } else {
                BackendChoice::Tty
            }
        }
    };

    match resolved {
        BackendChoice::Tty => backend_udev::run_tty(),
        BackendChoice::Winit | BackendChoice::Auto => {
            backend_winit::run_winit(open_demo_menu, screenshot_path)
        }
    }
}

fn print_help() {
    println!(
        "\
Nagi WM (凪) — Ultra-minimal, battery-saving Wayland compositor

USAGE:
    nagi-wm [OPTIONS]

OPTIONS:
    --tty, --udev         Run directly on bare-metal TTY via DRM/KMS/libseat (for SDDM/GDM)
    --winit, --nested     Run nested inside an existing Wayland/X11 session
    --demo-menu           Start with the desktop right-click menu open
    --screenshot <PATH>   Capture an initial PNG screenshot after startup
    -V, --version         Print version information
    -h, --help            Print this help message"
    );
}

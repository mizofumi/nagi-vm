use std::env;
use std::path::PathBuf;

/// Returns the user's home directory.
pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// Returns `~/.config/nagi` (or `$XDG_CONFIG_HOME/nagi`).
pub fn config_dir() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"))
        .join("nagi")
}

/// Returns `~/.config/nagi/config.toml`.
pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

/// Returns `~/.config/nagi/themes`.
pub fn user_themes_dir() -> PathBuf {
    config_dir().join("themes")
}

/// Returns system theme directory `/usr/share/nagi-wm/themes`.
pub fn system_themes_dir() -> PathBuf {
    PathBuf::from("/usr/share/nagi-wm/themes")
}

/// Returns the Unix domain socket path for IPC (`$XDG_RUNTIME_DIR/nagi-wm.sock`).
pub fn ipc_socket_path() -> PathBuf {
    if let Ok(explicit) = env::var("NAGI_IPC_SOCKET") {
        return PathBuf::from(explicit);
    }
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let uid = unsafe { libc::getuid() };
            PathBuf::from(format!("/tmp/nagi-runtime-{uid}"))
        });
    let _ = std::fs::create_dir_all(&runtime);
    runtime.join("nagi-wm.sock")
}

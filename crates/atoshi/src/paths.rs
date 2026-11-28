//! Where Atoshi keeps its files on this machine.

use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// Atoshi's private folder: socket, sealed store, key file, models.
/// `ATOSHI_DATA_DIR` overrides it, e.g. to run a test instance beside the real one.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ATOSHI_DATA_DIR") {
        return PathBuf::from(dir);
    }
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support/Atoshi")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".local/share"))
            .join("atoshi")
    }
}

/// The local socket the relays use to reach the running app.
pub fn socket() -> PathBuf {
    data_dir().join("atoshi.sock")
}

/// Folders where installed Chromium-family browsers look for native messaging host manifests.
pub fn native_host_dirs() -> Vec<PathBuf> {
    let base = if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config"))
    };
    let browsers: &[&str] = if cfg!(target_os = "macos") {
        &["BraveSoftware/Brave-Browser", "BraveSoftware/Brave-Browser-Nightly", "Google/Chrome", "Chromium"]
    } else {
        &["BraveSoftware/Brave-Browser", "google-chrome", "chromium"]
    };
    browsers
        .iter()
        .map(|browser| base.join(browser))
        .filter(|profile| profile.is_dir())
        .map(|profile| profile.join("NativeMessagingHosts"))
        .collect()
}

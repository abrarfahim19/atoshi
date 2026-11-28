//! `atoshi install-native-host <extension-id>`: tells Chromium-family browsers
//! how to start `atoshi` as the extension's native messaging host.

use std::fs;
use std::process::ExitCode;

use crate::paths;

/// The host name the extension connects to; lowercase, digits, `_` and `.` only.
pub const HOST_NAME: &str = "dev.atoshi.host";

pub fn native_host(extension_id: Option<&str>) -> ExitCode {
    let Some(id) = extension_id.filter(|id| id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))) else {
        eprintln!("usage: atoshi install-native-host <extension-id>  (32 letters a–p, from brave://extensions)");
        return ExitCode::from(2);
    };
    let exe = match std::env::current_exe().and_then(|exe| exe.canonicalize()) {
        Ok(exe) => exe,
        Err(error) => {
            eprintln!("atoshi: cannot find its own path: {error}");
            return ExitCode::FAILURE;
        }
    };
    let manifest = serde_json::json!({
        "name": HOST_NAME,
        "description": "Atoshi browser Sensor",
        "path": exe,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{id}/")],
    });
    let manifest = serde_json::to_string_pretty(&manifest).expect("manifest is valid JSON");
    let mut installed = 0;
    for dir in paths::native_host_dirs() {
        let file = dir.join(format!("{HOST_NAME}.json"));
        match fs::create_dir_all(&dir).and_then(|()| fs::write(&file, &manifest)) {
            Ok(()) => {
                println!("installed {}", file.display());
                installed += 1;
            }
            Err(error) => eprintln!("skipped {}: {error}", file.display()),
        }
    }
    if installed == 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

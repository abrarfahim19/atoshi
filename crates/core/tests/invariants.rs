//! Invariants from AGENTS.md that the build can check.
//! A red test here means the change is wrong, not the test.

use std::fs;
use std::path::Path;

const CARGO_TOML: &str = include_str!("../Cargo.toml");

#[test]
fn core_depends_on_no_os_crate() {
    const OS_CRATES: [&str; 6] = [
        "objc2",
        "core-foundation",
        "core-graphics",
        "wayland",
        "evdev",
        "atoshi-sensors",
    ];
    for name in OS_CRATES {
        assert!(
            !CARGO_TOML.contains(name),
            "core must stay OS-neutral (ADR 0001); found `{name}` in crates/core/Cargo.toml"
        );
    }
}

#[test]
fn core_opens_no_network_connection() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for (path, text) in rust_sources(&src) {
        assert!(
            !text.contains("std::net"),
            "core must not open network connections; `std::net` used in {}",
            path.display()
        );
    }
}

fn rust_sources(dir: &Path) -> Vec<(std::path::PathBuf, String)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).expect("read core sources") {
        let path = entry.expect("read dir entry").path();
        if path.is_dir() {
            found.extend(rust_sources(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let text = fs::read_to_string(&path).expect("read source file");
            found.push((path, text));
        }
    }
    found
}

#[test]
fn the_store_keeps_records_never_signals() {
    let store = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/store.rs")).unwrap();
    assert!(
        !store.contains("Signal"),
        "Signals live in memory only; the store must never name or accept them"
    );
}

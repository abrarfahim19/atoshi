//! Prints two presence readings 3 s apart: `cargo run -p atoshi-sensors-macos --example presence`.

fn main() {
    let mut presence = atoshi_sensors_macos::Presence::new();
    for reading in 1..=2 {
        for signal in presence.sample() {
            println!("reading {reading}: {:?}", signal.kind);
        }
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

//! The app's private local socket. Relays connect here; nothing listens on
//! the network.

use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use atoshi_core::sensor::Sensor;

use serde_json::Value;

use crate::relay::{read_frame, write_frame};
use crate::{Event, Events, PAUSED, browser, paths};

/// Connected browser extensions, to tell them when Atoshi pauses.
static BROWSERS: Mutex<Vec<UnixStream>> = Mutex::new(Vec::new());

/// The browser extension as a Sensor: stopping it tells every connected
/// extension to stop sending; frames that still arrive are dropped.
pub struct BrowserSensor {
    running: bool,
}

impl BrowserSensor {
    pub fn new() -> Self {
        Self { running: false }
    }
}

impl Sensor for BrowserSensor {
    fn name(&self) -> &'static str {
        "browser"
    }

    fn start(&mut self) {
        tell_browsers(false);
        self.running = true;
    }

    fn stop(&mut self) {
        tell_browsers(true);
        self.running = false;
    }

    fn running(&self) -> bool {
        self.running
    }
}

/// `atoshi pause | resume | status`: switches Pause on the main thread (macOS)
/// or directly via `PAUSED` + `events` (Linux / headless tests).
fn control(mut stream: UnixStream, events: Events, paused_flag: &AtomicBool) {
    if std::ptr::eq(paused_flag, &PAUSED) && !crate::agent::is_own_binary(&stream) {
        eprintln!("atoshi: refused a control connection that did not come from `atoshi`");
        return;
    }
    let Ok(Some(frame)) = read_frame(&mut stream) else { return };
    let command = serde_json::from_slice::<Value>(&frame)
        .ok()
        .and_then(|message| message.get("command").and_then(Value::as_str).map(String::from));
    let paused = match command.as_deref() {
        #[cfg(target_os = "macos")]
        Some(command @ ("pause" | "resume")) if std::ptr::eq(paused_flag, &PAUSED) => {
            let pause = command == "pause";
            let _ = &events;
            let (send, receive) = std::sync::mpsc::channel();
            dispatch2::DispatchQueue::main().exec_async(move || {
                let _ = send.send(crate::menubar::set_paused(pause));
            });
            receive.recv().unwrap_or(pause)
        }
        Some(command @ ("pause" | "resume")) => {
            let pause = command == "pause";
            if paused_flag.swap(pause, Ordering::SeqCst) != pause {
                tell_browsers(pause);
                let _ = events.send(if pause { Event::Pause } else { Event::Resume });
            }
            pause
        }
        _ => paused_flag.load(Ordering::SeqCst),
    };
    let reply = serde_json::json!({"paused": paused}).to_string();
    let _ = write_frame(&mut stream, reply.as_bytes());
}

fn tell_browsers(paused: bool) {
    let message = serde_json::json!({"type": "pause", "paused": paused}).to_string();
    if let Ok(mut browsers) = BROWSERS.lock() {
        browsers.retain_mut(|stream| write_frame(stream, message.as_bytes()).is_ok());
    }
}

/// Starts accepting relay connections on a background thread.
pub fn serve(events: Events) -> io::Result<()> {
    let path = paths::socket();
    if let Some(dir) = path.parent() {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            return Err(io::Error::new(io::ErrorKind::AddrInUse, "Atoshi is already running"));
        }
        fs::remove_file(&path)?;
    }
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let events = events.clone();
            std::thread::spawn(move || handle(stream, events));
        }
    });
    Ok(())
}

fn handle(stream: UnixStream, events: Events) {
    handle_with(stream, events, &PAUSED);
}

fn handle_with(mut stream: UnixStream, events: Events, paused_flag: &AtomicBool) {
    let Ok(Some(hello)) = read_frame(&mut stream) else { return };
    let relay = serde_json::from_slice::<Value>(&hello)
        .ok()
        .and_then(|hello| hello.get("relay").and_then(Value::as_str).map(String::from));
    match relay.as_deref() {
        Some("native-host") => {}
        Some("mcp") => return crate::mcp::serve(stream),
        Some("control") => return control(stream, events, paused_flag),
        Some("sensor") => return sensor_ingest(stream, events, paused_flag),
        _ => return,
    }
    eprintln!("atoshi: browser connected");
    if let (Ok(mut writer), Ok(mut browsers)) = (stream.try_clone(), BROWSERS.lock()) {
        let state = serde_json::json!({"type": "pause", "paused": paused_flag.load(Ordering::SeqCst)}).to_string();
        if write_frame(&mut writer, state.as_bytes()).is_ok() {
            browsers.push(writer);
        }
    }
    while let Ok(Some(frame)) = read_frame(&mut stream) {
        if paused_flag.load(Ordering::SeqCst) {
            continue;
        }
        if frame.starts_with(br#"{"type":"x_degraded""#) {
            eprintln!("atoshi: the X adapter sees no posts on x.com/home; X may have renamed its hooks (extension/x.js SELECTORS)");
            continue;
        }
        let event = if let Some(visits) = browser::backfill(&frame) {
            Some(Event::Backfill(visits))
        } else if let Some((surface, posts)) = browser::x_batch(&frame) {
            Some(Event::X { surface, posts })
        } else {
            browser::signal(&frame, SystemTime::now()).map(Event::Signal)
        };
        if let Some(event) = event
            && events.send(event).is_err()
        {
            return;
        }
    }
    eprintln!("atoshi: browser disconnected");
}

/// Accepts privacy-safe Signals from external application adapters (`atoshi ingest`).
/// When Paused, drops incoming frames immediately and informs the adapter so it
/// stops at the source (Invariant 5).
fn sensor_ingest(mut stream: UnixStream, events: Events, paused_flag: &AtomicBool) {
    while let Ok(Some(frame)) = read_frame(&mut stream) {
        if paused_flag.load(Ordering::SeqCst) {
            let reply = serde_json::json!({"accepted": false, "paused": true, "signals": 0}).to_string();
            if write_frame(&mut stream, reply.as_bytes()).is_err() {
                return;
            }
            continue;
        }
        let signals = browser::adapter_signals(&frame, SystemTime::now());
        let count = signals.len();
        for sig in signals {
            if events.send(Event::Signal(sig)).is_err() {
                return;
            }
        }
        let reply = serde_json::json!({"accepted": count > 0, "paused": false, "signals": count}).to_string();
        if write_frame(&mut stream, reply.as_bytes()).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use atoshi_core::{EpisodeBuilder, Intent, Record, Rules, Source, Store};

    #[test]
    fn external_sensor_ingest_collects_sealed_episodes_and_honors_pause() {
        let tmp = std::env::temp_dir().join(format!("atoshi-ingest-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let paused = AtomicBool::new(false);
        let (events, rx) = std::sync::mpsc::channel::<Event>();
        let (mut client, server_side) = UnixStream::pair().unwrap();

        std::thread::scope(|scope| {
            let ev_clone = events.clone();
            let paused_ref = &paused;
            let worker = scope.spawn(move || handle_with(server_side, ev_clone, paused_ref));

            // 1. Live capture: send app transition + input counts over the sensor socket.
            write_frame(&mut client, br#"{"type":"hello","relay":"sensor"}"#).unwrap();
            write_frame(
                &mut client,
                br#"{"type":"app","app_id":"md.obsidian","app_name":"Obsidian","title":"Distributed Systems Notes","keys":140,"clicks":6}"#,
            )
            .unwrap();
            let ack1 = String::from_utf8(read_frame(&mut client).unwrap().unwrap()).unwrap();
            assert!(ack1.contains(r#""accepted":true"#) && ack1.contains(r#""signals":3"#));

            // 2. Flip local `paused` on: sensor frames must be rejected at the socket boundary.
            paused.store(true, Ordering::SeqCst);
            write_frame(
                &mut client,
                br#"{"type":"app","app_name":"SecretApp","title":"Should Never Be Recorded","keys":99}"#,
            )
            .unwrap();
            let ack_paused = String::from_utf8(read_frame(&mut client).unwrap().unwrap()).unwrap();
            assert!(ack_paused.contains(r#""accepted":false"#) && ack_paused.contains(r#""paused":true"#));

            drop(client);
            worker.join().unwrap();
        });

        // 3. Drain collected Signals through EpisodeBuilder -> sealed Store and verify privacy on disk.
        let mut builder = EpisodeBuilder::new(Rules::default());
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_760_000_000);
        let mut idx = 0u64;
        while let Ok(Event::Signal(mut sig)) = rx.try_recv() {
            sig.at = t0 + Duration::from_secs(idx * 5);
            idx += 1;
            let _ = builder.push(sig);
        }
        let episodes = builder.flush(t0 + Duration::from_secs(90));
        assert_eq!(episodes.len(), 1, "Obsidian session must close into 1 Episode, SecretApp dropped");
        assert_eq!(episodes[0].metrics.keys, 140);

        let key = [7u8; 32];
        let store = Store::open(tmp.join("episodes"), &key).unwrap();
        for ep in episodes {
            let (label, topic) = crate::data::meaning(&ep);
            let intent = Intent::heuristic(label, ep.metrics.keys, ep.metrics.attended.as_secs(), 0);
            store.append(&Record { episode: ep, label, topic, intent, source: Source::Live }).unwrap();
        }
        let stored = store.read_all().unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].intent, Some(Intent::Writing));

        // Raw sealed bytes on disk must never contain the window title in cleartext.
        for entry in fs::read_dir(tmp.join("episodes")).unwrap() {
            let bytes = fs::read(entry.unwrap().path()).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains("Distributed Systems Notes"));
            assert!(!String::from_utf8_lossy(&bytes).contains("SecretApp"));
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn control_socket_toggles_pause_and_emits_events_hermetically() {
        let paused = AtomicBool::new(false);
        let (events, rx) = std::sync::mpsc::channel::<Event>();

        std::thread::scope(|scope| {
            let (mut client, server_side) = UnixStream::pair().unwrap();
            let ev_clone = events.clone();
            let paused_ref = &paused;
            scope.spawn(move || handle_with(server_side, ev_clone, paused_ref));

            write_frame(&mut client, br#"{"type":"hello","relay":"control"}"#).unwrap();
            write_frame(&mut client, br#"{"command":"pause"}"#).unwrap();
            let reply: Value = serde_json::from_slice(&read_frame(&mut client).unwrap().unwrap()).unwrap();
            assert_eq!(reply["paused"], true);
            assert!(paused.load(Ordering::SeqCst));
        });

        assert!(matches!(rx.try_recv(), Ok(Event::Pause)));
    }
}

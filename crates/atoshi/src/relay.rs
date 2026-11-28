//! Thin relays between stdio and the app's local socket. All logic stays in
//! the app. Frames are native messaging's: a 4-byte native-endian length,
//! then UTF-8 JSON.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::process::ExitCode;

use crate::paths;

/// Chrome lets the browser send frames up to 64 MiB to a host.
pub const MAX_FRAME: usize = 64 * 1024 * 1024;

/// Reads one frame; `None` when the other side closed cleanly.
pub fn read_frame(reader: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut length = [0u8; 4];
    match reader.read_exact(&mut length) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = u32::from_ne_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("frame of {length} bytes is too large")));
    }
    let mut payload = vec![0; length];
    reader.read_exact(&mut payload)?;
    Ok(Some(payload))
}

pub fn write_frame(writer: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    let length = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
    writer.write_all(&length.to_ne_bytes())?;
    writer.write_all(payload)?;
    writer.flush()
}

/// `atoshi native-host`: started by the browser, relays the extension's frames
/// to the app and the app's frames back.
pub fn native_host() -> ExitCode {
    let mut socket = match UnixStream::connect(paths::socket()) {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("atoshi native-host: Atoshi is not running ({error})");
            return ExitCode::FAILURE;
        }
    };
    if write_frame(&mut socket, br#"{"type":"hello","relay":"native-host"}"#).is_err() {
        return ExitCode::FAILURE;
    }
    if let Ok(mut from_app) = socket.try_clone() {
        std::thread::spawn(move || {
            let mut stdout = io::stdout().lock();
            while let Ok(Some(frame)) = read_frame(&mut from_app) {
                if write_frame(&mut stdout, &frame).is_err() {
                    break;
                }
            }
        });
    }
    let mut stdin = io::stdin().lock();
    while let Ok(Some(frame)) = read_frame(&mut stdin) {
        if write_frame(&mut socket, &frame).is_err() {
            break;
        }
    }
    let _ = socket.shutdown(Shutdown::Both);
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_up_to_one_megabyte() {
        let big = vec![b'x'; 1024 * 1024];
        let messages: [&[u8]; 3] = [b"{}", br#"{"type":"page","url":"https://x.com/home"}"#, &big];
        let mut wire = Vec::new();
        for message in messages {
            write_frame(&mut wire, message).unwrap();
        }
        let mut reader = wire.as_slice();
        for message in messages {
            assert_eq!(read_frame(&mut reader).unwrap().as_deref(), Some(message));
        }
        assert_eq!(read_frame(&mut reader).unwrap(), None);
    }

    #[test]
    fn an_oversized_length_is_rejected() {
        let wire = ((MAX_FRAME + 1) as u32).to_ne_bytes();
        assert!(read_frame(&mut wire.as_slice()).is_err());
    }
}

/// `atoshi pause | resume | status`: asks the running app, prints its state.
pub fn control(command: &str) -> ExitCode {
    let mut socket = match UnixStream::connect(paths::socket()) {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("atoshi {command}: Atoshi is not running ({error})");
            return ExitCode::FAILURE;
        }
    };
    let hello = br#"{"type":"hello","relay":"control"}"#;
    let request = format!(r#"{{"command":"{command}"}}"#);
    if write_frame(&mut socket, hello).and_then(|()| write_frame(&mut socket, request.as_bytes())).is_err() {
        return ExitCode::FAILURE;
    }
    match read_frame(&mut socket) {
        Ok(Some(reply)) => {
            let paused = serde_json::from_slice::<serde_json::Value>(&reply)
                .ok()
                .and_then(|v| v.get("paused").and_then(serde_json::Value::as_bool))
                .unwrap_or(false);
            println!("{}", if paused { "Atoshi is paused: nothing is recorded." } else { "Atoshi is learning." });
            ExitCode::SUCCESS
        }
        _ => ExitCode::FAILURE,
    }
}

/// `atoshi ingest [json]`: sends one or more privacy-safe adapter Signal JSON
/// objects (argument or newline-delimited stdin) to the running app's local socket.
/// Returns exit code 2 when Atoshi is Paused so external adapters stop at the source.
pub fn ingest(args: &[String]) -> ExitCode {
    let payloads: Vec<String> = if let Some(inline) = args.first() {
        if inline == "-h" || inline == "--help" {
            println!("usage: atoshi ingest ['{{\"type\":\"app\",\"app\":\"Obsidian\",\"title\":\"Vault\",\"keys\":12}}']");
            return ExitCode::SUCCESS;
        }
        vec![inline.clone()]
    } else {
        let mut text = String::new();
        if io::stdin().read_to_string(&mut text).is_err() {
            return ExitCode::FAILURE;
        }
        text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
    };
    if payloads.is_empty() {
        eprintln!("atoshi ingest: expected JSON argument or JSON lines on stdin");
        return ExitCode::from(2);
    }
    let mut socket = match UnixStream::connect(paths::socket()) {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("atoshi ingest: Atoshi is not running ({error})");
            return ExitCode::FAILURE;
        }
    };
    if write_frame(&mut socket, br#"{"type":"hello","relay":"sensor"}"#).is_err() {
        return ExitCode::FAILURE;
    }
    let mut last_paused = false;
    for line in payloads {
        if write_frame(&mut socket, line.as_bytes()).is_err() {
            return ExitCode::FAILURE;
        }
        match read_frame(&mut socket) {
            Ok(Some(reply)) => {
                let text = String::from_utf8_lossy(&reply);
                println!("{text}");
                if text.contains(r#""paused":true"#) {
                    last_paused = true;
                    break;
                }
            }
            _ => return ExitCode::FAILURE,
        }
    }
    let _ = socket.shutdown(Shutdown::Both);
    if last_paused { ExitCode::from(2) } else { ExitCode::SUCCESS }
}

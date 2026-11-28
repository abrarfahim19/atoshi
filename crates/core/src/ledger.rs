//! The Ledger: every answer each Agent has received, sealed like the store
//! and chained by SHA-256, so a removed or altered entry is detected on load.

use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::seal::Sealer;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub at: SystemTime,
    /// The Agent's program path.
    pub agent: String,
    /// e.g. `ask` or `read:taste:coarse`.
    pub what: String,
    /// The purpose the Agent gave.
    pub purpose: String,
    /// The exact answer sent, or `None` when the user denied it.
    pub answer: Option<Value>,
}

pub struct Ledger {
    path: PathBuf,
    sealer: Sealer,
    head: [u8; 32],
}

impl Ledger {
    /// Opens the Ledger at `path` and checks its chain. An error means an entry
    /// was removed, reordered or altered.
    pub fn open(path: impl Into<PathBuf>, key: &[u8; 32]) -> io::Result<(Self, Vec<Entry>)> {
        let path = path.into();
        let sealer = Sealer::new(key);
        let mut head = [0u8; 32];
        let mut entries = Vec::new();
        if path.exists() {
            for plain in sealer.read(&path)? {
                let value: Value = serde_json::from_slice(&plain).map_err(|_| tampered())?;
                if value.get("prev").and_then(Value::as_str) != Some(hex(&head).as_str()) {
                    return Err(tampered());
                }
                head = Sha256::new().chain_update(head).chain_update(&plain).finalize().into();
                entries.push(Entry::from_json(&value).ok_or_else(tampered)?);
            }
        }
        Ok((Self { path, sealer, head }, entries))
    }

    pub fn append(&mut self, entry: &Entry) -> io::Result<()> {
        let mut value = entry.to_json();
        value["prev"] = json!(hex(&self.head));
        let plain = serde_json::to_vec(&value).map_err(io::Error::other)?;
        self.sealer.append(&self.path, &plain)?;
        self.head = Sha256::new().chain_update(self.head).chain_update(&plain).finalize().into();
        Ok(())
    }
}

fn tampered() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the Ledger was altered: an entry is missing, out of order or changed")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Entry {
    fn to_json(&self) -> Value {
        json!({
            "at": self.at.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
            "agent": self.agent,
            "what": self.what,
            "purpose": self.purpose,
            "answer": self.answer,
        })
    }

    fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            at: UNIX_EPOCH + Duration::from_millis(value.get("at")?.as_u64()?),
            agent: value.get("agent")?.as_str()?.to_string(),
            what: value.get("what")?.as_str()?.to_string(),
            purpose: value.get("purpose")?.as_str()?.to_string(),
            answer: value.get("answer").filter(|answer| !answer.is_null()).cloned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn entry(i: u64) -> Entry {
        Entry {
            at: UNIX_EPOCH + Duration::from_secs(i),
            agent: "/usr/local/bin/claude".into(),
            what: "read:taste:coarse".into(),
            purpose: "personalise answers".into(),
            answer: Some(json!({"topics": ["Rust"]})),
        }
    }

    fn path(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("atoshi-ledger-{name}-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        path
    }

    #[test]
    fn entries_round_trip_and_the_chain_holds() {
        let path = path("ok");
        let (mut ledger, existing) = Ledger::open(&path, &[3; 32]).unwrap();
        assert!(existing.is_empty());
        for i in 0..3 {
            ledger.append(&entry(i)).unwrap();
        }
        let (_, entries) = Ledger::open(&path, &[3; 32]).unwrap();
        assert_eq!(entries, (0..3).map(entry).collect::<Vec<_>>());
    }

    #[test]
    fn removing_an_entry_is_detected() {
        let path = path("removed");
        let (mut ledger, _) = Ledger::open(&path, &[4; 32]).unwrap();
        for i in 0..3 {
            ledger.append(&entry(i)).unwrap();
        }
        // Cut the middle sealed entry out of the file.
        let bytes = fs::read(&path).unwrap();
        let first = 28 + u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
        let second = first + 28 + u32::from_le_bytes(bytes[first..first + 4].try_into().unwrap()) as usize;
        fs::write(&path, [&bytes[..first], &bytes[second..]].concat()).unwrap();
        assert!(Ledger::open(&path, &[4; 32]).is_err());
    }

    #[test]
    fn altering_an_entry_is_detected() {
        let path = path("altered");
        let (mut ledger, _) = Ledger::open(&path, &[5; 32]).unwrap();
        ledger.append(&entry(0)).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        fs::write(&path, bytes).unwrap();
        assert!(Ledger::open(&path, &[5; 32]).is_err());
    }
}

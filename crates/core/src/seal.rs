//! Sealed append-only files: each entry is `[length u32 LE][nonce 24][XChaCha20-Poly1305 ciphertext]`.
//! Shared by the store and the Ledger (ADR 0004).

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use crate::store::random_bytes;

pub(crate) struct Sealer {
    cipher: XChaCha20Poly1305,
}

impl Sealer {
    pub(crate) fn new(key: &[u8; 32]) -> Self {
        Self { cipher: XChaCha20Poly1305::new(key.into()) }
    }

    /// Seals `plain` and appends it to `path` (created 0600).
    pub(crate) fn append(&self, path: &Path, plain: &[u8]) -> io::Result<()> {
        let nonce = random_bytes::<24>()?;
        let sealed = self
            .cipher
            .encrypt(XNonce::from_slice(&nonce), plain)
            .map_err(|_| io::Error::other("sealing failed"))?;
        let mut frame = Vec::with_capacity(4 + 24 + sealed.len());
        frame.extend_from_slice(&(sealed.len() as u32).to_le_bytes());
        frame.extend_from_slice(&nonce);
        frame.extend_from_slice(&sealed);
        OpenOptions::new().create(true).append(true).mode(0o600).open(path)?.write_all(&frame)
    }

    /// The plaintext of every complete entry in `path`, in order.
    pub(crate) fn read(&self, path: &Path) -> io::Result<Vec<Vec<u8>>> {
        let mut bytes = Vec::new();
        File::open(path)?.read_to_end(&mut bytes)?;
        let mut entries = Vec::new();
        let mut rest = bytes.as_slice();
        while rest.len() >= 28 {
            let length = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
            // An entry still being appended is not there yet; stop before it.
            let Some(sealed) = rest.get(28..28 + length) else { break };
            let plain = self
                .cipher
                .decrypt(XNonce::from_slice(&rest[4..28]), sealed)
                .map_err(|_| corrupt(path))?;
            entries.push(plain);
            rest = &rest[28 + length..];
        }
        Ok(entries)
    }
}

pub(crate) fn corrupt(path: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("{} cannot be opened with this key or is damaged", path.display()))
}

//! Sealed append-only files: each entry is `[length u32 LE][nonce 24][XChaCha20-Poly1305 ciphertext]`.
//! Shared by the store and the Ledger (ADR 0004).

use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use crate::store::random_bytes;

/// Validates that `path` points to a non-symlink regular file with no parent-directory
/// traversal (`..`) components, anchored to a canonicalized parent directory.
fn resolve_sealed_path(path: &Path) -> io::Result<PathBuf> {
    if path.as_os_str().is_empty()
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "sealed file path must not contain parent-directory traversal",
        ));
    }
    let Some(file_name) = path.file_name() else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "missing sealed file name"));
    };
    if file_name.is_empty() || file_name == "." || file_name == ".." {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid sealed file name"));
    }
    let raw_parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let canonical_parent = raw_parent.canonicalize()?;
    let resolved = canonical_parent.join(file_name);
    if resolved.parent() != Some(canonical_parent.as_path()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "sealed file escaped parent directory"));
    }
    if let Ok(meta) = fs::symlink_metadata(&resolved)
        && (meta.file_type().is_symlink() || !meta.file_type().is_file())
    {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "sealed target must be a regular file"));
    }
    Ok(resolved)
}

pub(crate) struct Sealer {
    cipher: XChaCha20Poly1305,
}

impl Sealer {
    pub(crate) fn new(key: &[u8; 32]) -> Self {
        Self { cipher: XChaCha20Poly1305::new(key.into()) }
    }

    /// Seals `plain` and appends it to `path` (created 0600).
    pub(crate) fn append(&self, path: &Path, plain: &[u8]) -> io::Result<()> {
        let safe_path = resolve_sealed_path(path)?;
        let nonce = random_bytes::<24>()?;
        let sealed = self
            .cipher
            .encrypt(XNonce::from_slice(&nonce), plain)
            .map_err(|_| io::Error::other("sealing failed"))?;
        let mut frame = Vec::with_capacity(4 + 24 + sealed.len());
        frame.extend_from_slice(&(sealed.len() as u32).to_le_bytes());
        frame.extend_from_slice(&nonce);
        frame.extend_from_slice(&sealed);
        let mut file = OpenOptions::new().create(true).append(true).mode(0o600).open(&safe_path)?;
        file.set_permissions(Permissions::from_mode(0o600))?;
        file.write_all(&frame)
    }

    /// The plaintext of every complete entry in `path`, in order.
    pub(crate) fn read(&self, path: &Path) -> io::Result<Vec<Vec<u8>>> {
        let safe_path = resolve_sealed_path(path)?;
        let mut bytes = Vec::new();
        File::open(&safe_path)?.read_to_end(&mut bytes)?;
        let mut entries = Vec::new();
        let mut rest = bytes.as_slice();
        while rest.len() >= 28 {
            let length = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
            // An entry still being appended is not there yet; stop before it.
            let Some(sealed) = rest.get(28..28 + length) else { break };
            let plain = self
                .cipher
                .decrypt(XNonce::from_slice(&rest[4..28]), sealed)
                .map_err(|_| corrupt(&safe_path))?;
            entries.push(plain);
            rest = &rest[28 + length..];
        }
        Ok(entries)
    }
}

pub(crate) fn corrupt(path: &Path) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("{} cannot be opened with this key or is damaged", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_parent_traversal_and_directory_targets() {
        let sealer = Sealer::new(&[7u8; 32]);
        assert_eq!(sealer.read(Path::new("../secret.sealed")).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(sealer.append(Path::new("sub/../escape.sealed"), b"hi").unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(sealer.append(Path::new("."), b"hi").unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }
}

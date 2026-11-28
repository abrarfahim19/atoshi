//! The store's 256-bit key. Release builds on macOS keep it in the Keychain
//! (ADR 0004). Debug builds, Linux (until Secret Service lands) and test runs
//! with `ATOSHI_DATA_DIR` keep it in a 0600 file, because the Keychain asks
//! again after every rebuild of an unsigned binary. A release build moves an
//! existing key file into the Keychain, so data from a debug build stays readable.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;

use atoshi_core::store::random_bytes;

use crate::paths;

pub fn store_key() -> io::Result<[u8; 32]> {
    #[cfg(target_os = "macos")]
    if !cfg!(debug_assertions) && std::env::var_os("ATOSHI_DATA_DIR").is_none() {
        return keychain_key();
    }
    file_key()
}

fn key_file() -> std::path::PathBuf {
    paths::data_dir().join("store.key")
}

fn read_key_file() -> Option<io::Result<[u8; 32]>> {
    let bytes = fs::read(key_file()).ok()?;
    Some(bytes.try_into().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "store.key is not 32 bytes")))
}

fn file_key() -> io::Result<[u8; 32]> {
    if let Some(key) = read_key_file() {
        return key;
    }
    let key = random_bytes::<32>()?;
    fs::create_dir_all(paths::data_dir())?;
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(key_file())?.write_all(&key)?;
    Ok(key)
}

#[cfg(target_os = "macos")]
fn keychain_key() -> io::Result<[u8; 32]> {
    use security_framework::passwords::{get_generic_password, set_generic_password};
    const SERVICE: &str = "dev.atoshi";
    const ACCOUNT: &str = "store-key";
    /// errSecItemNotFound: only then is it safe to create or import a key.
    const NOT_FOUND: i32 = -25300;

    match get_generic_password(SERVICE, ACCOUNT) {
        Ok(bytes) => bytes.try_into().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Keychain key is not 32 bytes")),
        Err(error) if error.code() == NOT_FOUND => {
            // Keep data written by a debug build readable: adopt its key file.
            let key = match read_key_file() {
                Some(key) => key?,
                None => random_bytes::<32>()?,
            };
            set_generic_password(SERVICE, ACCOUNT, &key).map_err(io::Error::other)?;
            let _ = fs::remove_file(key_file());
            Ok(key)
        }
        // Denied or locked: never replace the key, or every stored day would be lost.
        Err(error) => Err(io::Error::other(format!("Keychain: {error}"))),
    }
}

# Sealed daily files instead of a database

Atoshi stores Episodes in one append-only file per day. Each record is sealed with XChaCha20-Poly1305 under a random 256-bit key held in the macOS Keychain (Linux: Secret Service), so neither other apps nor AI coding tools with file access can read it. The data is small (on the order of 100 KB a day): daily rollups stay in memory, older days are opened on demand, deleting a day deletes a file, and Export decrypts to plain text only when the user asks.

## Considered Options

- **SQLite + SQLCipher:** easy queries, but it adds a C crypto dependency and a database engine we would barely use.

## Consequences

- There is no SQL; Lenses re-run by scanning day files in order.
- Losing the Keychain item loses the data, so an encrypted key backup is needed later.

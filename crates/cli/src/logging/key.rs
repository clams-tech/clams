#![doc = r" The machine's private masking key, created once beside (never inside) the log directory."]

use std::{
    fs::{self, OpenOptions},
    io::{self, Read as _, Write as _},
    path::Path,
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;

use super::mask::KEY_BYTES;

#[doc = r" Reads the key at `path`; only when it does not exist, creates it with fresh random bytes and"]
#[doc = r" owner-only permissions, reading the winner's key if another command created it first."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the I/O error of creating or reading the file, or `InvalidData` when an existing"]
#[doc = r" file is not exactly one key long; delete it to have a new key created."]
pub(super) fn load_or_create(path: &Path) -> io::Result<[u8; KEY_BYTES]> {
    match read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => match create(path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => read(path),
            created => created,
        },
        read => read,
    }
}

#[doc = r" Writes a new key to a private temporary file, then links it into place so a concurrent"]
#[doc = r" command either sees no key or a complete one."]
fn create(path: &Path) -> io::Result<[u8; KEY_BYTES]> {
    if let Some(parent) = path.parent() {
        super::files::create_private_dir(parent)?;
    }
    let staging = path.with_extension(format!("{}.tmp", clams_ledger::Uuid::new_v4().simple()));
    let key = random_key();
    let written = write_private(&staging, &key).and_then(|()| fs::hard_link(&staging, path));
    let removed = fs::remove_file(&staging);
    written?;
    removed?;
    Ok(key)
}

fn write_private(path: &Path, key: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path)?;
    file.write_all(key)?;
    file.sync_all()
}

fn read(path: &Path) -> io::Result<[u8; KEY_BYTES]> {
    let mut bytes = Vec::with_capacity(KEY_BYTES);
    fs::File::open(path)?
        .take(
            u64::try_from(KEY_BYTES)
                .map_err(io::Error::other)?
                .saturating_add(1),
        )
        .read_to_end(&mut bytes)?;
    <[u8; KEY_BYTES]>::try_from(bytes.as_slice()).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "log key {} is not {KEY_BYTES} bytes ({error}); delete it so a new key is created",
                path.display()
            ),
        )
    })
}

#[doc = r" Two version-4 UUIDs from the operating system's random source: 244 random bits."]
fn random_key() -> [u8; KEY_BYTES] {
    let first = clams_ledger::Uuid::new_v4();
    let second = clams_ledger::Uuid::new_v4();
    let mut key = [0; KEY_BYTES];
    for (slot, byte) in key
        .iter_mut()
        .zip(first.as_bytes().iter().chain(second.as_bytes()))
    {
        *slot = *byte;
    }
    key
}

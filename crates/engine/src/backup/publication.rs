#![doc = "Staging and previous-directory paths for publishing a restored root."]

use std::io;
use std::path::{Path, PathBuf};

use uuid::Uuid;

pub(crate) fn staging_directory(
    destination: &Path,
    operation_id: Uuid,
) -> Result<PathBuf, io::Error> {
    let parent = destination.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "destination has no parent directory",
        )
    })?;
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "destination has no UTF-8 file name",
            )
        })?;
    Ok(parent.join(format!(".{name}.{operation_id}.building")))
}

pub(crate) fn previous_directory(
    destination: &Path,
    operation_id: Uuid,
) -> Result<PathBuf, io::Error> {
    let parent = destination.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "destination has no parent directory",
        )
    })?;
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "destination has no UTF-8 file name",
            )
        })?;
    Ok(parent.join(format!(".{name}.{operation_id}.previous")))
}

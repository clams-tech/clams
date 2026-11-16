#![doc = "Atomic report file replacement that preserves the old file through a hard link."]

use std::fmt::{Display, Write as _};

use super::{File, OpenOptions, Path, PathBuf, ProjectionError, Uuid, fs, io};
use crate::backup::previous_directory;
use crate::seams::DurableFs;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;

pub(crate) fn staging_path(
    destination: &Path,
    operation_id: Uuid,
) -> Result<PathBuf, ProjectionError> {
    let parent = destination.parent().ok_or(ProjectionError::InvalidRequest(
        "report file destination has no parent",
    ))?;
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(ProjectionError::InvalidRequest(
            "report file destination has no UTF-8 file name",
        ))?;
    Ok(parent.join(format!(".{name}.{operation_id}.building")))
}

#[doc = " Replaces the destination atomically while preserving its old inode through a"]
#[doc = " same-directory hard link. The caller must own the destination exclusively for"]
#[doc = " the duration of publication and must not mutate its contents in place. The"]
#[doc = " hard-link-only policy keeps preservation work and storage constant-size."]
pub(crate) fn publish_file(
    staging: &Path,
    destination: &Path,
    operation_id: Uuid,
    durable: &DurableFs,
) -> Result<Option<PathBuf>, ProjectionError> {
    publish_file_with_sync(staging, destination, operation_id, |directory| {
        durable.sync_directory(directory)
    })
}

fn publish_file_with_sync(
    staging: &Path,
    destination: &Path,
    operation_id: Uuid,
    mut sync: impl FnMut(&Path) -> io::Result<()>,
) -> Result<Option<PathBuf>, ProjectionError> {
    let parent = destination.parent().ok_or(ProjectionError::InvalidRequest(
        "report file destination has no parent",
    ))?;
    let previous = if destination.exists() {
        let previous = previous_directory(destination, operation_id).map_err(|source| {
            ProjectionError::Io {
                action: "derive preserved report file path",
                path: destination.to_path_buf(),
                source,
            }
        })?;
        if previous.exists() {
            return Err(ProjectionError::Io {
                action: "preserve previous report file",
                path: previous,
                source: io::Error::new(io::ErrorKind::AlreadyExists, "preserved path exists"),
            });
        }
        preserve_existing(destination, &previous)?;
        if let Err(primary) = sync(parent) {
            let cleanup = fs::remove_file(&previous).err();
            let cleanup_sync = sync(parent).err();
            let source = publication_failure(
                &primary,
                "destination was not replaced",
                Some((&previous, cleanup.as_ref())),
                cleanup_sync.as_ref(),
            );
            return Err(ProjectionError::Io {
                action: "sync preserved report file before replacement",
                path: parent.to_path_buf(),
                source,
            });
        }
        Some(previous)
    } else {
        None
    };

    if let Err(primary) = fs::rename(staging, destination) {
        let cleanup = previous
            .as_ref()
            .and_then(|path| fs::remove_file(path).err());
        let cleanup_sync = previous.as_ref().and_then(|_| sync(parent).err());
        let source = publication_failure(
            &primary,
            &format!(
                "replacement did not occur; the original destination remains at {}",
                destination.display()
            ),
            previous.as_deref().map(|path| (path, cleanup.as_ref())),
            cleanup_sync.as_ref(),
        );
        return Err(ProjectionError::Io {
            action: "publish report file",
            path: destination.to_path_buf(),
            source,
        });
    }

    if let Err(primary) = sync(parent) {
        let detail = match &previous {
            Some(previous) => format!(
                "replacement is currently visible at {}; preserved previous output is at {}; parent-directory durability is not confirmed",
                destination.display(),
                previous.display(),
            ),
            None => format!(
                "replacement is currently visible at {}; parent-directory durability is not confirmed",
                destination.display(),
            ),
        };
        return Err(ProjectionError::Io {
            action: "confirm durable report file publication",
            path: parent.to_path_buf(),
            source: io::Error::other(format!("{primary}; {detail}")),
        });
    }
    Ok(previous)
}

fn preserve_existing(destination: &Path, previous: &Path) -> Result<(), ProjectionError> {
    fs::hard_link(destination, previous).map_err(|source| ProjectionError::Io {
        action: "preserve previous report file with a same-directory hard link",
        path: previous.to_path_buf(),
        source: io::Error::other(format!(
            "hard-link preservation failed: {source}; destination was left untouched"
        )),
    })
}

fn publication_failure(
    primary: &io::Error,
    state: &str,
    previous: Option<(&Path, Option<&io::Error>)>,
    cleanup_sync: Option<&io::Error>,
) -> io::Error {
    let mut detail = format!("{primary}; {state}");
    if let Some((path, cleanup)) = previous {
        match cleanup {
            Some(error) => {
                let _write_result = write!(
                    detail,
                    "; preserved previous file may remain at {} because cleanup failed: {error}",
                    path.display()
                );
            }
            None => {
                let _write_result = write!(
                    detail,
                    "; preserved previous link was removed from {}",
                    path.display()
                );
            }
        }
    }
    if let Some(error) = cleanup_sync {
        let _write_result = write!(
            detail,
            "; directory sync after cleanup failed, so cleanup durability is not confirmed: {error}"
        );
    }
    io::Error::other(detail)
}

pub(crate) fn create_staging_file(staging: &Path) -> Result<File, ProjectionError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    options.open(staging).map_err(|source| ProjectionError::Io {
        action: "create report staging file",
        path: staging.to_path_buf(),
        source,
    })
}

pub(crate) fn cleanup_failed_staging(staging: &Path, primary: &impl Display) -> io::Result<()> {
    match fs::remove_file(staging) {
        Ok(()) => Ok(()),
        Err(cleanup) if cleanup.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(cleanup) => Err(io::Error::other(format!(
            "{primary}; cleanup failed: {cleanup}"
        ))),
    }
}


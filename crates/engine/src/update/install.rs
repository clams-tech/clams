#![doc = "Resolving the running Clams executable path and atomically staging and replacing it on disk."]

use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::seams::DurableFs;

use super::UpdateError;

#[doc = "Resolves the canonical filesystem path of the running Clams executable."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`UpdateError::InstallPath`] when the current executable path cannot be queried or canonicalized."]
pub fn current_install_path() -> Result<PathBuf, UpdateError> {
    let current = std::env::current_exe().map_err(|error| UpdateError::InstallPath {
        reason: error.to_string(),
    })?;
    fs::canonicalize(&current).map_err(|error| UpdateError::InstallPath {
        reason: format!("could not resolve {}: {error}", current.display()),
    })
}

#[doc = "A staged executable file created in the target directory, removed automatically if not installed."]
pub(super) struct StagedBinary {
    path: PathBuf,
    file: Option<File>,
}

impl StagedBinary {
    #[doc = "Creates a new unique staging file beside `install_path`, failing fast if the directory is not writable."]
    pub(super) fn create_beside(install_path: &Path) -> Result<Self, UpdateError> {
        let parent = parent_directory(install_path)?;
        let file_name = install_path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| UpdateError::InstallPath {
                reason: format!("{} has no executable file name", install_path.display()),
            })?;
        let staging_path = parent.join(format!(".{file_name}.update-{}.tmp", Uuid::new_v4()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o755);
        }
        let file = options
            .open(&staging_path)
            .map_err(UpdateError::io("create staged binary", &staging_path))?;
        Ok(Self {
            path: staging_path,
            file: Some(file),
        })
    }

    #[doc = "Writes `bytes` to the staged file, syncs it, and replaces `install_path`."]
    pub(super) fn write_and_replace(
        mut self,
        install_path: &Path,
        bytes: &[u8],
    ) -> Result<(), UpdateError> {
        let mut file = self.file.take().ok_or_else(|| UpdateError::InstallPath {
            reason: "staged binary handle was already closed".to_owned(),
        })?;
        file.write_all(bytes)
            .map_err(UpdateError::io("write staged binary", &self.path))?;
        file.sync_all()
            .map_err(UpdateError::io("sync staged binary", &self.path))?;
        drop(file);
        replace_executable(&self.path, install_path)?;
        let parent = parent_directory(install_path)?;
        DurableFs::os()
            .sync_directory(parent)
            .map_err(UpdateError::io("sync install directory", parent))?;
        self.path.clear();
        Ok(())
    }
}

impl Drop for StagedBinary {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            drop(self.file.take());
            drop(fs::remove_file(&self.path));
        }
    }
}

fn parent_directory(install_path: &Path) -> Result<&Path, UpdateError> {
    let parent = install_path
        .parent()
        .ok_or_else(|| UpdateError::InstallPath {
            reason: format!("{} has no parent directory", install_path.display()),
        })?;
    if parent.as_os_str().is_empty() {
        return Err(UpdateError::InstallPath {
            reason: format!("{} has an empty parent directory", install_path.display()),
        });
    }
    Ok(parent)
}

#[cfg(not(windows))]
fn replace_executable(staging_path: &Path, install_path: &Path) -> Result<(), UpdateError> {
    fs::rename(staging_path, install_path).map_err(UpdateError::io("replace", install_path))
}

#[cfg(windows)]
fn replace_executable(staging_path: &Path, install_path: &Path) -> Result<(), UpdateError> {
    let backup = backup_path(install_path)?;
    if backup.exists() {
        drop(fs::remove_file(&backup));
    }
    let moved_existing = if install_path.exists() {
        fs::rename(install_path, &backup)
            .map_err(UpdateError::io("move running binary aside", install_path))?;
        true
    } else {
        false
    };
    if let Err(error) = fs::rename(staging_path, install_path) {
        if moved_existing {
            drop(fs::rename(&backup, install_path));
        }
        return Err(UpdateError::io("replace", install_path)(error));
    }
    if moved_existing {
        drop(fs::remove_file(&backup));
    }
    Ok(())
}

#[cfg(windows)]
fn backup_path(install_path: &Path) -> Result<PathBuf, UpdateError> {
    let parent = parent_directory(install_path)?;
    let name = install_path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| UpdateError::InstallPath {
            reason: format!("{} has no executable file name", install_path.display()),
        })?;
    Ok(parent.join(format!("{name}.old")))
}

#![doc = "Filesystem operations trait whose failure changes what a crash leaves durable."]

use std::fmt::Debug;
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Arc;

#[doc = r" Filesystem operations whose failure changes what a crash or error leaves"]
#[doc = r" durable: renames, directory creation, and file or directory syncs."]
pub(crate) trait FsOps: Debug + Send + Sync {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn sync_directory(&self, directory: &Path) -> io::Result<()>;
    fn sync_file(&self, file: &File, path: &Path) -> io::Result<()>;
}

#[derive(Debug)]
struct OsFs;

impl FsOps for OsFs {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    #[cfg(unix)]
    fn sync_directory(&self, directory: &Path) -> io::Result<()> {
        File::open(directory)?.sync_all()
    }

    #[cfg(not(unix))]
    fn sync_directory(&self, _directory: &Path) -> io::Result<()> {
        Ok(())
    }

    fn sync_file(&self, file: &File, _path: &Path) -> io::Result<()> {
        file.sync_all()
    }
}

#[doc = r" Shared handle to the filesystem implementation used by durable writers."]
#[derive(Clone, Debug)]
pub(crate) struct DurableFs(pub(crate) Arc<dyn FsOps>);

impl DurableFs {
    pub(crate) fn os() -> Self {
        Self(Arc::new(OsFs))
    }

    pub(crate) fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.0.rename(from, to)
    }

    pub(crate) fn sync_directory(&self, directory: &Path) -> io::Result<()> {
        self.0.sync_directory(directory)
    }

    pub(crate) fn sync_file(&self, file: &File, path: &Path) -> io::Result<()> {
        self.0.sync_file(file, path)
    }
}

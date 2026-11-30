#![doc = r" Filesystem boundaries shared by publication and engine-owned directories."]

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

#[doc = r" Resolves aliases before rejecting publication overlapping a live root."]
pub(crate) fn validate_output_destination(root: &Path, destination: &Path) -> io::Result<PathBuf> {
    let root = fs::canonicalize(root)?;
    let destination = resolve_destination(destination, &root)?;
    if destination.starts_with(&root) || root.starts_with(&destination) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "output destination overlaps the active engine root",
        ));
    }
    Ok(destination)
}

fn resolve_destination(path: &Path, root: &Path) -> io::Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut resolved = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                resolved.pop();
            }
            Component::CurDir => {}
            Component::Prefix(prefix) => {
                resolved.push(prefix.as_os_str());
            }
            component @ (Component::RootDir | Component::Normal(_)) => {
                resolved.push(component.as_os_str());
                match fs::symlink_metadata(&resolved) {
                    Ok(metadata) => {
                        if metadata.file_type().is_symlink() && resolved.starts_with(root) {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidInput,
                                "output destination traverses a root-owned symlink",
                            ));
                        }
                        resolved = fs::canonicalize(&resolved)?;
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }
    Ok(resolved)
}


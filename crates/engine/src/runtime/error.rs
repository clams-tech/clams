#![doc = "`EngineError`: root, adapter, storage and filesystem failures of engine operations."]

use super::{Error, Path, PathBuf, ProjectionError, RootError, StorageError, io};

#[doc = r" Root orchestration, adapter, cancellation, or integrity failure."]
#[derive(Debug, Error)]
pub enum EngineError {
    #[doc = r" Root lifecycle or manifest failure."]
    #[error(transparent)]
    Root(#[from] RootError),
    #[doc = r" Engine-neutral storage operation failed."]
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[doc = r" Journal selection, format, or immutable validation failed."]
    #[error(transparent)]
    Projection(#[from] ProjectionError),
    #[doc = r" Concrete adapter construction or opening failed."]
    #[error("storage adapter operation failed: {0}")]
    Adapter(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[doc = r" A root manifest and its physical store disagree on durable identity."]
    #[error("root manifest and selected storage adapter identity do not match")]
    RootIdentityMismatch,
    #[doc = r" Filesystem operation failed."]
    #[error("failed to {action} at {path}: {source}")]
    Io {
        #[doc = r" Operation being attempted."]
        action: &'static str,
        #[doc = r" Relevant path."]
        path: PathBuf,
        #[doc = r" Underlying filesystem failure."]
        #[source]
        source: io::Error,
    },
}

impl EngineError {
    pub(crate) fn adapter(error: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self::Adapter(Box::new(error))
    }

    pub(crate) fn io(action: &'static str, path: &Path, source: io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_path_buf(),
            source,
        }
    }
}

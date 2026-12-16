#![doc = "The Engine value: the open SQLite engine used by CLI and application workflows."]

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clams_ledger::{ConnectionId, Generation, Revision};
use clams_storage_sqlite::api::{
    ConnectionCursor, ConnectionRecord, IntegrityReport, Page, PageLimit, PreparedConnection,
    PublishedGeneration, ROOT_FORMAT_VERSION, RootId, RootInfo, StorageError,
};
use clams_storage_sqlite::{SqliteConfig, SqliteStore};
use thiserror::Error;

use crate::local::{LocalEngineFactory, LocalFactoryError};
use crate::seams::Seams;
use crate::{EngineKind, EngineRead, EngineReader, ProjectionError, Root, RootError, RootMode};

#[doc = r" Open `SQLite` engine used by CLI and application workflows."]
pub struct Engine {
    pub(crate) root: Arc<Root>,
    pub(crate) store: SqliteStore,
    pub(crate) sqlite: SqliteConfig,
    pub(crate) seams: Seams,
    pub(crate) stale_policy: crate::StalePolicy,
}

impl fmt::Debug for Engine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Engine")
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}

mod access;
mod error;
mod lifecycle;
mod mutations;

pub use error::EngineError;
pub use mutations::{ConnectionDeletion, DeletionRevocation};

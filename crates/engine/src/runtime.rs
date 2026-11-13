#![doc = "The Engine value: the open SQLite engine used by CLI and application workflows."]

use std::fmt;
use std::io::{self};
use std::path::{Path, PathBuf};

use clams_ledger::ConnectionId;
use clams_ledger::{Generation, Revision};
use clams_storage_sqlite::SqliteStore;
use clams_storage_sqlite::api::{
    ConnectionCursor, ConnectionRecord, IntegrityReport, Page, PageLimit, PreparedConnection,
    PublishedGeneration, ROOT_FORMAT_VERSION, RootInfo, StorageError,
};
use thiserror::Error;

use crate::local::LocalEngineFactory;
use crate::seams::Seams;
use crate::{EngineKind, EngineRead, ProjectionError, Root, RootError, RootMode};

#[doc = r" Open `SQLite` engine used by CLI and application workflows."]
pub struct Engine {
    pub(crate) root: Root,
    pub(crate) store: SqliteStore,
    pub(crate) seams: Seams,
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

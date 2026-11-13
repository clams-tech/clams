#![doc = r" Database-file backup of the root and restoration of it into a new root."]

use std::path::PathBuf;

use uuid::Uuid;

#[doc = r" Request to write a consistent copy of the root database to a new file."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRequest {
    #[doc = r" Backup file to create. It must not already exist."]
    pub destination: PathBuf,
    #[doc = "Include remembered connection credentials and current RPC cookies after offline preflight."]
    pub include_credentials: bool,
}

#[doc = r" Published result of one backup."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupReceipt {
    #[doc = r" Backup file which was created."]
    pub destination: PathBuf,
    #[doc = r" Root identity recorded in the backup."]
    pub root_id: Uuid,
    #[doc = r" Source data revision the backup represents."]
    pub data_revision: u64,
}

#[doc = r" Request to create a new root from a backup file."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreRequest {
    #[doc = r" Backup file produced by `Engine::backup`."]
    pub backup: PathBuf,
    #[doc = r" New root path. Existing paths are rejected."]
    pub destination: PathBuf,
}

#[doc = r" Result of restoration into a new independently openable root."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreReceipt {
    #[doc = r" Canonical restored root path."]
    pub root: PathBuf,
    #[doc = r" Root identity of the restored root, equal to the backup's."]
    pub root_id: Uuid,
    #[doc = r" Data revision the restored root starts at."]
    pub data_revision: u64,
}

mod create;
mod publication;
mod restore;
pub(crate) use publication::previous_directory;

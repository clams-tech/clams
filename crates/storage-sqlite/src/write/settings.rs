#![doc = "Atomically writes book settings and the existing reporting-currency selection."]

use crate::api::{MetadataChangeSet, StorageError, catalogue::CatalogueChangeSet};
use crate::codec::map_sql_error;
use crate::{SqliteStorage, read_root};
use clams_ledger::Revision;

impl SqliteStorage {
    #[doc = "Commits reporting-currency catalogue edits and the settings metadata replacement together."]
    #[doc = "Omitted edits retain their current values; no new storage shape is introduced."]
    #[doc = "# Errors"]
    #[doc = "Rejects invalid catalogue or metadata edits without committing either, or returns a database error."]
    pub fn apply_settings(
        &mut self,
        catalogue: Option<&CatalogueChangeSet>,
        metadata: Option<&MetadataChangeSet>,
    ) -> Result<Revision, StorageError> {
        if let Some(changes) = catalogue {
            changes.validate()?;
        }
        if let Some(changes) = metadata {
            changes.validate()?;
        }
        let tx = super::begin_write(&mut self.connection, "updating settings")?;
        let mut revision = read_root(&tx)?.data_revision;
        if let Some(changes) = catalogue {
            revision = crate::catalogue::stage_catalogue(&tx, changes)?;
        }
        if let Some(changes) = metadata {
            revision = super::metadata::stage_metadata(&tx, changes)?;
        }
        tx.commit()
            .map_err(|error| map_sql_error("committing settings", error))?;
        Ok(revision)
    }
}

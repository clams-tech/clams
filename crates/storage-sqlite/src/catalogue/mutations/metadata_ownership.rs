#![doc = r" Put of metadata ownership."]

use crate::api::StorageError;
use crate::api::catalogue::MetadataOwnership;
use rusqlite::Transaction;

use super::super::{active_connection, write_ownership};

pub(super) fn put(tx: &Transaction<'_>, record: &MetadataOwnership) -> Result<(), StorageError> {
    for owner in &record.owners {
        active_connection(tx, *owner)?;
    }
    write_ownership(tx, record)
}

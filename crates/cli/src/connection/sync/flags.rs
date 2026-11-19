#![doc = r" Rejects syncing a connection whose stored kind has no provider sync."]

use std::error::Error;

use clams_storage_sqlite::api::ConnectionKind;

#[doc = r" Rejects an import-only `kind` before any write or network access."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the import-only rejection naming connection import."]
pub(super) fn check(kind: ConnectionKind) -> Result<(), Box<dyn Error>> {
    if kind.has_configure_command() {
        return Ok(());
    }
    Err(import_only(kind))
}

#[doc = r" The rejection for syncing an import-only connection."]
pub(super) fn import_only(kind: ConnectionKind) -> Box<dyn Error> {
    format!(
        "{0} connections are import-only and have no provider sync; use connection import {0}",
        kind.as_str()
    )
    .into()
}

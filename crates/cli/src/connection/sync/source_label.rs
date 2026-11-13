#![doc = "Names the onchain source a sync failure refers to by its label for display."]

use std::{collections::BTreeMap, error::Error};

use clams_engine::{
    EngineRead,
    connections::{ConnectionSyncError, ConnectionSyncRow, SyncRequestReason},
};
use clams_ledger::ConnectionId;

use crate::storage::CliResult;

#[doc = r" The label of the onchain source `error`'s request reason names, when that source still"]
#[doc = r" exists."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a storage error when the source cannot be read."]
pub(super) fn of_error(
    read: &EngineRead<'_>,
    error: Option<ConnectionSyncError>,
) -> CliResult<Option<String>> {
    let Some(source) = error
        .and_then(ConnectionSyncError::request_reason)
        .and_then(SyncRequestReason::onchain_source)
    else {
        return Ok(None);
    };
    Ok(read
        .onchain_source(source)?
        .map(|record| record.definition.label))
}

#[doc = r" The source label for each failed row whose reason names an existing onchain source."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a storage error when a source cannot be read."]
pub(super) fn of_rows(
    read: &EngineRead<'_>,
    rows: &[ConnectionSyncRow],
) -> CliResult<BTreeMap<ConnectionId, String>> {
    let mut labels = BTreeMap::new();
    for row in rows {
        if let Some(label) = of_error(read, row.error_code)? {
            labels.insert(row.connection_id, label);
        }
    }
    Ok(labels)
}

#[doc = r" `failure` with its onchain source named by `label` when it is the row's own `error`."]
pub(super) fn name_source(
    failure: Box<dyn Error>,
    error: Option<ConnectionSyncError>,
    label: Option<&str>,
) -> Box<dyn Error> {
    match (error, label) {
        (Some(error), Some(label))
            if failure.downcast_ref::<ConnectionSyncError>() == Some(&error) =>
        {
            Box::new(error.with_source_label(label.to_owned()))
        }
        _ => failure,
    }
}

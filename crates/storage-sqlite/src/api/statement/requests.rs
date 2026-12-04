#![doc = r" Statement import requests and their validation."]

use crate::api::StorageError;
use crate::api::{JsonBound, bounded_json};
use clams_journal::statement::{
    MAX_STATEMENT_ARCHIVE_ID_BYTES, MAX_STATEMENT_BYTES, MAX_STATEMENT_EVENT_ID_BYTES,
    MAX_STATEMENT_ORIGINAL_BYTES, MAX_STATEMENT_POLICY_BYTES, StatementArchive,
    StatementDisposition, StatementEvent, StatementEventOutcome, StatementSourceRow,
};
use clams_ledger::Revision;
use serde::{Deserialize, Serialize};
const MAX_STATEMENT_ENDPOINT_BYTES: usize = 256 * 1024;
#[doc = r" One explicit event CAS; replacements require the previous revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatementEventChange {
    #[doc = r" Complete new interpretation."]
    pub event: StatementEvent,
    #[doc = r" Expected current revision or absence."]
    pub expected_revision: Option<Revision>,
}
#[doc = r" One whole statement import: the file, its parsed rows and its interpretations, committed once."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportStatementRequest {
    #[doc = r" Caller-established statement network, absent for source-neutral raw imports."]
    pub network: Option<bitcoin::Network>,
    #[doc = r" File metadata keyed by content identity."]
    pub archive: StatementArchive,
    #[doc = r" Exact original bytes, including malformed content."]
    pub original: Vec<u8>,
    #[doc = r" Rows parsed once from the original, in ascending row order."]
    pub rows: Vec<StatementSourceRow>,
    #[doc = r" Distinct event changes."]
    pub events: Vec<StatementEventChange>,
    #[doc = r" Explicit audit time for transfer staleness."]
    pub now_millis: i64,
}
#[doc = r" What one import commit did."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatementImportCommit {
    #[doc = r" Root revision after the commit, or the file's earlier revision when nothing changed."]
    pub revision: Revision,
    #[doc = r" False when the identical file was already imported and no correction was supplied."]
    pub imported: bool,
    #[doc = r" Ordered outcomes in input event order; empty when nothing changed."]
    pub outcomes: Vec<StatementEventOutcome>,
}
impl ImportStatementRequest {
    #[doc = r" Builds a statement import request with no network, rows or event changes yet."]
    #[must_use]
    pub const fn new(archive: StatementArchive, original: Vec<u8>, now_millis: i64) -> Self {
        Self {
            network: None,
            archive,
            original,
            rows: Vec::new(),
            events: Vec::new(),
            now_millis,
        }
    }

    #[doc = r" Sets the caller-established statement network."]
    #[must_use]
    pub const fn with_network(mut self, network: bitcoin::Network) -> Self {
        self.network = Some(network);
        self
    }

    #[doc = r" Sets the parsed source rows in ascending row order."]
    #[must_use]
    pub fn with_rows(mut self, rows: Vec<StatementSourceRow>) -> Self {
        self.rows = rows;
        self
    }

    #[doc = r" Sets the distinct event changes."]
    #[must_use]
    pub fn with_events(mut self, events: Vec<StatementEventChange>) -> Self {
        self.events = events;
        self
    }

    #[doc = r" Validates the input bound and the identity of every row and event."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects oversized files, unordered rows, duplicate events and invalid events."]
    pub fn validate(&self) -> Result<(), StorageError> {
        archive_valid(&self.archive)?;
        if self.original.len() > MAX_STATEMENT_ORIGINAL_BYTES {
            return Err(StorageError::InvalidInput(
                "statement original exceeds the 64 MiB input bound".into(),
            ));
        }
        let mut previous = 0_u64;
        for row in &self.rows {
            if row.row_number <= previous {
                return Err(StorageError::InvalidInput(
                    "statement rows must have ascending one-based row numbers".into(),
                ));
            }
            previous = row.row_number;
        }
        let mut ids = std::collections::BTreeSet::new();
        for change in &self.events {
            event_valid(&change.event)?;
            if change.event.archive_id != self.archive.id {
                return Err(StorageError::InvalidInput(
                    "statement event names a different archive".into(),
                ));
            }
            if let StatementDisposition::Endpoint(endpoint) = &change.event.disposition {
                let revision = Revision(1);
                derived_endpoint_valid(endpoint, revision)?;
            }
            if !ids.insert(&change.event.id) {
                return Err(StorageError::InvalidInput(
                    "duplicate statement event".into(),
                ));
            }
        }
        Ok(())
    }
}
pub(super) fn archive_valid(archive: &StatementArchive) -> Result<(), StorageError> {
    archive_id_valid(&archive.id)?;
    archive_id_valid(&archive.source)?;
    archive_id_valid(&archive.wallet_id)?;
    let wallet = archive
        .wallet_id
        .parse::<clams_ledger::ConnectionId>()
        .map_err(|e| StorageError::InvalidInput(e.to_string()))?;
    if wallet.to_string() != archive.wallet_id {
        return Err(StorageError::InvalidInput(
            "statement wallet must use canonical UUID identity".into(),
        ));
    }
    if archive.policy_binding.len() > MAX_STATEMENT_POLICY_BYTES {
        return Err(StorageError::InvalidInput(
            "statement archive exceeds bounds".into(),
        ));
    }
    Ok(())
}
pub(super) fn event_valid(event: &StatementEvent) -> Result<(), StorageError> {
    event_id_valid(&event.id)?;
    archive_id_valid(&event.archive_id)?;
    if event.evidence_binding.len() > 8192 {
        return Err(StorageError::InvalidInput(
            "statement evidence binding exceeds bounds".into(),
        ));
    }
    let maximum_statement_row_number = crate::api::checked_size_u64(
        MAX_STATEMENT_ORIGINAL_BYTES,
        "statement original byte maximum",
    )?
    .checked_add(1)
    .ok_or_else(|| StorageError::InvalidInput("statement maximum row number exceeds u64".into()))?;
    if event
        .row_number
        .is_some_and(|row| row == 0 || row > maximum_statement_row_number)
        || (event.row_number.is_none()
            && matches!(
                event.disposition,
                StatementDisposition::Endpoint(_)
                    | StatementDisposition::Trade(_)
                    | StatementDisposition::Movement(_)
                    | StatementDisposition::Onchain(_)
                    | StatementDisposition::LiquidChain(_)
            ))
    {
        return Err(StorageError::InvalidInput(
            "invalid statement row number".into(),
        ));
    }
    disposition_valid(event)
}

fn disposition_valid(event: &StatementEvent) -> Result<(), StorageError> {
    match &event.disposition {
        StatementDisposition::Endpoint(endpoint) => {
            if endpoint_key(endpoint)? != event.id {
                return Err(StorageError::InvalidInput(
                    "statement event must use canonical endpoint identity".into(),
                ));
            }
        }
        StatementDisposition::Trade(trade) => {
            if format!("{}:{}", trade.facts().wallet_id, trade.facts().source_id) != event.id {
                return Err(StorageError::InvalidInput(
                    "statement event must use canonical trade identity".into(),
                ));
            }
        }
        StatementDisposition::Movement(movement) => {
            if format!(
                "{}:{}",
                movement.facts().wallet_id,
                movement.facts().source_id
            ) != event.id
            {
                return Err(StorageError::InvalidInput(
                    "statement event must use canonical movement identity".into(),
                ));
            }
        }
        StatementDisposition::Onchain(_) => (),
        StatementDisposition::LiquidChain(txid) => {
            let id = txid
                .parse::<elements::Txid>()
                .map_err(StorageError::invalid_because(
                    "invalid Liquid statement transaction ID",
                ))?;
            if id.to_string() != *txid {
                return Err(StorageError::InvalidInput(
                    "Liquid statement transaction ID must use canonical hexadecimal".into(),
                ));
            }
        }
        StatementDisposition::Review { reason } | StatementDisposition::Unavailable { reason } => {
            if reason.is_empty() || reason.len() > 4096 {
                return Err(StorageError::InvalidInput(
                    "invalid statement review reason".into(),
                ));
            }
        }
    }
    Ok(())
}
fn archive_id_valid(id: &str) -> Result<(), StorageError> {
    if id.is_empty() || id.len() > MAX_STATEMENT_ARCHIVE_ID_BYTES {
        return Err(StorageError::InvalidInput(
            "invalid statement identity".into(),
        ));
    }
    Ok(())
}
fn event_id_valid(id: &str) -> Result<(), StorageError> {
    if id.is_empty() || id.len() > MAX_STATEMENT_EVENT_ID_BYTES {
        return Err(StorageError::InvalidInput(
            "invalid statement event identity".into(),
        ));
    }
    Ok(())
}
pub(super) fn derived_endpoint_valid(
    endpoint: &clams_journal::transfer::TransferEndpoint,
    revision: Revision,
) -> Result<(), StorageError> {
    revision_valid(revision)?;
    bounded_limit(endpoint, MAX_STATEMENT_ENDPOINT_BYTES)
}
#[doc = r" Canonical statement event identity of a managed or Lightning endpoint."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns invalid input when the Lightning wallet identity cannot be decoded."]
pub fn endpoint_key(
    endpoint: &clams_journal::transfer::TransferEndpoint,
) -> Result<String, StorageError> {
    use clams_journal::transfer::TransferEndpoint;
    match endpoint {
        TransferEndpoint::Managed(_) => {
            Ok(format!("{}:{}", endpoint.wallet_id(), endpoint.source_id()))
        }
        TransferEndpoint::Lightning(endpoint) => {
            let wallet = endpoint.wallet().map_err(StorageError::invalid_because(
                "invalid statement Lightning wallet",
            ))?;
            Ok(clams_source::phoenix::statement_event_id(
                wallet,
                endpoint.native_source_id(),
            ))
        }
    }
}
pub(super) fn revision_valid(revision: Revision) -> Result<(), StorageError> {
    if revision.0 == 0 || revision.0 > clams_ledger::MAX_DURABLE_COUNTER {
        return Err(StorageError::InvalidInput(
            "invalid statement revision".into(),
        ));
    }
    Ok(())
}
pub(super) fn bounded(value: &impl Serialize) -> Result<(), StorageError> {
    bounded_limit(value, MAX_STATEMENT_BYTES)
}
fn bounded_limit(value: &impl Serialize, maximum: usize) -> Result<(), StorageError> {
    bounded_json(
        value,
        &JsonBound {
            maximum,
            resource: "statement bytes",
            maximum_label: "statement byte maximum",
            actual_label: "statement byte count",
            operation: "measuring statement",
        },
    )
}

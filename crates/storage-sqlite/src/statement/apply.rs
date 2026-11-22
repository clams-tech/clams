#![doc = r" Application of statement events to the archive with conflict handling."]

use super::{Connection, Revision, StorageError, archive_at, event_at, store_event};
use crate::api::ConflictKind;
use crate::api::ProjectionConflict;
use crate::api::statement::StatementEventChange;
use clams_journal::statement::{StatementDisposition, StatementEvent, StatementEventRecord};
#[derive(Clone)]
pub(super) struct ArchiveMetadata {
    pub(super) source: String,
    pub(super) wallet_id: String,
    pub(super) policy_binding: String,
}
pub(super) fn metadata(
    connection: &Connection,
    id: &str,
    cache: &mut std::collections::BTreeMap<String, ArchiveMetadata>,
) -> Result<ArchiveMetadata, StorageError> {
    if let Some(value) = cache.get(id) {
        return Ok(value.clone());
    }
    let archive = archive_at(connection, id)?
        .ok_or_else(|| StorageError::MissingDependency("original statement archive".into()))?;
    let archive = archive.archive;
    let value = ArchiveMetadata {
        source: archive.source,
        wallet_id: archive.wallet_id,
        policy_binding: archive.policy_binding,
    };
    cache.insert(id.into(), value.clone());
    Ok(value)
}
pub(super) fn apply_event(
    connection: &Connection,
    change: &StatementEventChange,
    revision: Revision,
    cache: &mut std::collections::BTreeMap<String, ArchiveMetadata>,
) -> Result<(Vec<String>, String), StorageError> {
    let archive = metadata(connection, &change.event.archive_id, cache)?;
    let wallet = disposition_wallet(&change.event.disposition);
    if wallet.is_some_and(|wallet| *wallet != archive.wallet_id) {
        return Err(StorageError::InvalidInput(
            "statement wallet and activity disagree".into(),
        ));
    }
    if let StatementDisposition::Onchain(transaction) = &change.event.disposition
        && change.event.id != format!("{}:{}", archive.wallet_id, transaction.txid)
    {
        return Err(StorageError::InvalidInput(
            "statement event must use its wallet and Bitcoin transaction identity".into(),
        ));
    }
    if let StatementDisposition::LiquidChain(txid) = &change.event.disposition
        && change.event.id != format!("{}:liquid:{txid}", archive.wallet_id)
    {
        return Err(StorageError::InvalidInput(
            "statement event must use its wallet and Liquid transaction identity".into(),
        ));
    }
    let existing = event_at(connection, &change.event.id)?;
    if let Some(previous) = &existing {
        let old = metadata(connection, &previous.event.archive_id, cache)?;
        if old.source != archive.source || old.wallet_id != archive.wallet_id {
            return Err(StorageError::InvalidInput(
                "statement identity cannot change source or wallet".into(),
            ));
        }
        if change
            .expected_revision
            .is_some_and(|r| r != previous.revision)
        {
            return Err(cas(change, existing.as_ref()));
        }
        if old.policy_binding == archive.policy_binding
            && previous.event.evidence_binding == change.event.evidence_binding
            && equivalent(&previous.event.disposition, &change.event.disposition)
        {
            return Ok((Vec::new(), change.event.id.clone()));
        }
        if change.expected_revision.is_none() {
            return retain_conflict(connection, change, revision);
        }
    } else if change.expected_revision.is_some() {
        return Err(cas(change, None));
    }
    store_event(
        connection,
        &StatementEventRecord {
            event: change.event.clone(),
            revision,
        },
    )?;
    Ok((
        vec![format!("statement-event:{}", change.event.id)],
        change.event.id.clone(),
    ))
}
fn disposition_wallet(disposition: &StatementDisposition) -> Option<&str> {
    match disposition {
        StatementDisposition::Endpoint(endpoint) => Some(endpoint.wallet_id()),
        StatementDisposition::Trade(trade) => Some(trade.facts().wallet_id.as_str()),
        StatementDisposition::Movement(movement) => Some(movement.facts().wallet_id.as_str()),
        StatementDisposition::Onchain(_)
        | StatementDisposition::LiquidChain(_)
        | StatementDisposition::Review { .. }
        | StatementDisposition::Unavailable { .. } => None,
    }
}
fn cas(change: &StatementEventChange, existing: Option<&StatementEventRecord>) -> StorageError {
    StorageError::Conflict {
        kind: ConflictKind::Projection(ProjectionConflict::TransferRevision),
        expected: change.expected_revision.map(|r| r.0),
        actual: existing.map(|r| r.revision.0),
    }
}
fn retain_conflict(
    connection: &Connection,
    change: &StatementEventChange,
    revision: Revision,
) -> Result<(Vec<String>, String), StorageError> {
    let event = conflict_event(&change.event)?;
    let id = event.id.clone();
    if let Some(previous) = event_at(connection, &id)? {
        if previous.event == event {
            return Ok((Vec::new(), id));
        }
        return Err(StorageError::InvalidInput(
            "statement conflict identity reused".into(),
        ));
    }
    store_event(connection, &StatementEventRecord { event, revision })?;
    Ok((vec![format!("statement-event:{id}")], id))
}

pub(super) fn conflict_event(event: &StatementEvent) -> Result<StatementEvent, StorageError> {
    let mut result = event.clone();
    result.id = crate::api::statement::conflict_event_id(event)?;
    result.disposition = StatementDisposition::Review {
        reason: format!(
            "statement correction requires explicit acceptance for {}",
            event.id
        ),
    };
    Ok(result)
}
pub(super) fn equivalent(left: &StatementDisposition, right: &StatementDisposition) -> bool {
    match (left, right) {
        (StatementDisposition::Endpoint(a), StatementDisposition::Endpoint(b)) => {
            equivalent_endpoint(a, b)
        }
        (StatementDisposition::Trade(a), StatementDisposition::Trade(b)) => {
            let mut facts = a.facts().clone();
            facts.revision = b.facts().revision;
            facts == *b.facts()
        }
        (StatementDisposition::Movement(a), StatementDisposition::Movement(b)) => {
            let mut facts = a.facts().clone();
            facts.revision = b.facts().revision;
            facts == *b.facts()
        }
        _ => left == right,
    }
}

fn equivalent_endpoint(
    left: &clams_journal::transfer::TransferEndpoint,
    right: &clams_journal::transfer::TransferEndpoint,
) -> bool {
    use clams_journal::transfer::TransferEndpoint;
    match (left, right) {
        (TransferEndpoint::Managed(left), TransferEndpoint::Managed(right)) => {
            let mut facts = left.facts().clone();
            facts.revision = right.facts().revision;
            facts == *right.facts()
        }
        (TransferEndpoint::Lightning(left), TransferEndpoint::Lightning(right)) => {
            let mut facts = left.facts().clone();
            facts.revision = right.facts().revision;
            facts == *right.facts()
        }
        _ => false,
    }
}

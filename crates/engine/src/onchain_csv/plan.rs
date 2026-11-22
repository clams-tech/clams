#![doc = "Plans one onchain statement and the native chain rows it authorizes."]

use std::collections::BTreeMap;

use bitcoin::Txid;
use clams_journal::statement::{
    StatementArchive, StatementBitcoinTransaction, StatementDisposition, StatementEvent,
    StatementSourceRow,
};
use clams_storage_sqlite::{ChainCheckpoint, api::statement::StatementEventChange};

use super::{
    OnchainCsvError, OnchainCsvRequest, OnchainCsvRowPreview, checkpoint::Builder, hydrate,
    row::Row, wallet::Wallet,
};
use crate::{
    EngineRead,
    statement::{import::ImportPlan, pending_corrections, require_all_applied},
};

pub(super) const MISSING_INPUTS: &str = "the transaction needs a value and locking script for each spent output; map prevouts or hydrate from the configured Bitcoin source";
pub(super) const UNCONFIRMED: &str = "the transaction needs raw bytes and confirmed block coordinates; import these facts or hydrate from the configured Bitcoin source";

pub(super) fn prepare(
    read: &EngineRead<'_>,
    request: &OnchainCsvRequest<'_>,
    archive: StatementArchive,
    rows: &[Row],
    wallet: Wallet,
    layout_index: usize,
) -> Result<(ImportPlan, ChainCheckpoint), OnchainCsvError> {
    let indexed = index_rows(rows);
    let mut found = if wallet.review_reason.is_some() {
        BTreeMap::new()
    } else {
        hydrate::available(read, request, &indexed, &wallet)?
    };
    let mut chain = Builder::new(request);
    let events = events(
        read,
        request,
        &archive,
        rows,
        (&indexed, &wallet),
        &mut found,
        &mut chain,
    )?;
    let originals = rows
        .iter()
        .map(|row| retained_row(row, &indexed))
        .collect::<Result<Vec<_>, _>>()?;
    let chain = chain.finish(read, wallet)?;
    Ok((
        ImportPlan {
            archive,
            layout_index,
            original: request.bytes.to_vec(),
            rows: originals,
            events,
            now_millis: request.now_millis,
        },
        chain,
    ))
}

pub(super) fn inspect(
    read: &EngineRead<'_>,
    request: &OnchainCsvRequest<'_>,
    rows: &[Row],
    mut wallet: Wallet,
) -> Result<Vec<OnchainCsvRowPreview>, OnchainCsvError> {
    wallet.source = None;
    let indexed = index_rows(rows);
    let available = if wallet.review_reason.is_some() {
        BTreeMap::new()
    } else {
        hydrate::available(read, request, &indexed, &wallet)?
    };
    let store = &read.engine().store;
    rows.iter()
        .map(|row| {
            let conflict = row
                .txid
                .and_then(|txid| indexed.get(&txid))
                .is_some_and(|group| group.conflicting);
            let candidate = row.txid.and_then(|txid| available.get(&txid));
            let mut preview = row.preview(candidate, store, request)?;
            preview.review = transaction(row, conflict, wallet.review_reason, candidate)
                .err()
                .map(str::to_owned);
            Ok(preview)
        })
        .collect()
}

fn events(
    read: &EngineRead<'_>,
    request: &OnchainCsvRequest<'_>,
    archive: &StatementArchive,
    rows: &[Row],
    (indexed, wallet): (&BTreeMap<Txid, Group<'_>>, &Wallet),
    found: &mut BTreeMap<Txid, hydrate::Candidate>,
    chain: &mut Builder,
) -> Result<Vec<StatementEventChange>, OnchainCsvError> {
    let mut corrections = pending_corrections(request.corrections)
        .map_err(|error| OnchainCsvError::Invalid(error.message()))?;
    let mut events = Vec::new();
    for row in rows {
        let identity = row
            .txid
            .and_then(|txid| indexed.get(&txid).map(|group| (txid, group)));
        if let Some((_, group)) = identity
            && group.first.number != row.number
        {
            continue;
        }
        let conflict = identity.is_some_and(|(_, group)| group.conflicting);
        let candidate = row.txid.and_then(|txid| found.remove(&txid));
        let event_id = event_id(request, archive, row);
        let previous = read.statement_event(&event_id)?;
        let explicit = corrections.remove(event_id.as_str());
        let (disposition, facts) =
            match transaction(row, conflict, wallet.review_reason, candidate.as_ref()) {
                Ok(transaction) => {
                    let disposition = StatementDisposition::Onchain(transaction);
                    let changed = candidate.filter(|candidate| {
                        candidate.confirmation_changed(explicit)
                            || previous
                                .as_ref()
                                .is_none_or(|old| old.event.disposition != disposition)
                    });
                    (disposition, changed.map(|item| item.found))
                }
                Err(reason) => (
                    StatementDisposition::Review {
                        reason: reason.to_owned(),
                    },
                    None,
                ),
            };
        let expected_revision = explicit.or_else(|| {
            retry_revision(
                request,
                archive,
                previous.as_ref(),
                &disposition,
                facts.is_some(),
            )
        });
        if let Some(transaction) = facts
            && (previous.is_none() || expected_revision.is_some())
        {
            chain.push(transaction)?;
        }
        events.push(StatementEventChange {
            event: StatementEvent {
                id: event_id,
                archive_id: archive.id.clone(),
                row_number: Some(row.number),
                evidence_binding: row.evidence_binding()?,
                disposition,
            },
            expected_revision,
        });
    }
    require_all_applied(&corrections).map_err(|error| OnchainCsvError::Invalid(error.message()))?;
    Ok(events)
}

fn retry_revision(
    request: &OnchainCsvRequest<'_>,
    archive: &StatementArchive,
    prior: Option<&clams_journal::statement::StatementEventRecord>,
    disposition: &StatementDisposition,
    has_native_changes: bool,
) -> Option<clams_ledger::Revision> {
    let prior = prior.filter(|prior| prior.event.archive_id == archive.id)?;
    let settling = matches!(disposition, StatementDisposition::Onchain(_))
        && matches!(&prior.event.disposition, StatementDisposition::Review { reason } if reason == UNCONFIRMED || reason == MISSING_INPUTS || reason == super::wallet::NEEDS_SYNC);
    let backfill = request.hydrate.is_some()
        && has_native_changes
        && matches!(prior.event.disposition, StatementDisposition::Onchain(_));
    (settling || backfill).then_some(prior.revision)
}

pub(super) struct Group<'a> {
    pub(super) first: &'a Row,
    pub(super) conflicting: bool,
}

fn index_rows(rows: &[Row]) -> BTreeMap<Txid, Group<'_>> {
    let mut indexed: BTreeMap<Txid, Group<'_>> = BTreeMap::new();
    for row in rows {
        if let Some(txid) = row.txid {
            indexed
                .entry(txid)
                .and_modify(|group| {
                    group.conflicting |= group.first.facts != row.facts;
                })
                .or_insert(Group {
                    first: row,
                    conflicting: false,
                });
        }
    }
    indexed
}

fn event_id(request: &OnchainCsvRequest<'_>, archive: &StatementArchive, row: &Row) -> String {
    if let Some(txid) = row.txid {
        format!("{}:{txid}", request.connection_id)
    } else {
        format!("{}:row:{}", archive.id, row.number)
    }
}

fn retained_row(
    row: &Row,
    indexed: &BTreeMap<Txid, Group<'_>>,
) -> Result<StatementSourceRow, serde_json::Error> {
    let ambiguous = row
        .txid
        .and_then(|txid| indexed.get(&txid))
        .is_some_and(|group| group.conflicting);
    crate::statement::import::source_row(
        &crate::statement::Original::Onchain(row.original()),
        ambiguous,
    )
}

fn transaction<'a>(
    row: &'a Row,
    conflict: bool,
    unavailable: Option<&'static str>,
    candidate: Option<&'a hydrate::Candidate>,
) -> Result<StatementBitcoinTransaction, &'a str> {
    if conflict {
        return Err("rows for the same transaction report different Bitcoin facts");
    }
    if let Err(reason) = &row.facts {
        return Err(reason);
    }
    if let Some(reason) = unavailable {
        return Err(reason);
    }
    candidate.ok_or(UNCONFIRMED)?.transaction()
}

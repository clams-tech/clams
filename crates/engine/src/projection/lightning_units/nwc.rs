#![doc = r" Nostr Wallet Connect transactions read straight from the compact archive."]

use super::Sink;
use crate::Engine;
use crate::nwc_receipt_policy::{NwcReceiptPolicyEntry, entry_for};
use crate::projection::archive_materialization::Seen;
use crate::projection::{
    ArchivedJournalIssue, ArchivedJournalIssueKind, ArchivedSettlementFact,
    ArchivedSettlementRecord, ArchivedSettlementRole, ProjectionError, nwc_correlation_key,
};
use bitcoin::hex::DisplayHex as _;
use clams_ledger::ConnectionId;
use clams_source::{EntityKind, NwcPaymentFact, decode_nwc_stored_record};
use clams_storage_sqlite::{KeyedRows, MAX_NWC_PAGE_ROWS, NWC_TRANSACTION_ORIGIN, NwcTransaction};
use std::collections::BTreeSet;

const PAGE: usize = 1_000;

fn storage_error(error: impl Into<String>) -> ProjectionError {
    ProjectionError::SourceStorage(clams_storage_sqlite::api::StorageError::InvalidInput(
        error.into(),
    ))
}

fn record(
    connection: ConnectionId,
    row: &NwcTransaction,
    fact: NwcPaymentFact,
    policy: &[NwcReceiptPolicyEntry],
) -> Option<ArchivedSettlementRecord> {
    nwc_correlation_key(&fact)?;
    let id = row.provider_id.to_lower_hex_string();
    let settlement_fact = match entry_for(policy, &fact) {
        Some(entry) => ArchivedSettlementFact::NwcIncomingReceipt {
            fact,
            policy: Box::new(entry.clone()),
        },
        None => ArchivedSettlementFact::NwcPayment(fact),
    };
    Some(ArchivedSettlementRecord {
        role: ArchivedSettlementRole::SelectedNwc,
        observation_id: format!("{connection}:nwc:{id}"),
        canonical_entity_id: event_id(connection, &id),
        canonical_kind: EntityKind::LightningPayment.as_str().to_owned(),
        source_id: id,
        connection_id: connection.to_string(),
        source_authority: None,
        fact: settlement_fact,
    })
}

fn raise_unkeyed(
    sink: &mut Sink<'_>,
    connection: ConnectionId,
    policy: &[NwcReceiptPolicyEntry],
    row: &NwcTransaction,
) -> Result<(), ProjectionError> {
    let fact =
        decode_nwc_stored_record(&row.record).map_err(|error| storage_error(error.to_string()))?;
    if record(connection, row, fact, policy).is_none() {
        sink.issue(
            connection,
            &ArchivedJournalIssue {
                event_id: Some(event_id(connection, &row.provider_id.to_lower_hex_string())),
                observation_id: format!(
                    "{connection}:nwc:{}",
                    row.provider_id.to_lower_hex_string()
                ),
                kind: ArchivedJournalIssueKind::NeedsReview,
                detail: "NWC transaction has no payment hash to correlate".to_owned(),
                source_authority: None,
            },
        )?;
    }
    Ok(())
}

#[doc = r" Raises an issue for every transaction that names no payment hash. The rest settle under their"]
#[doc = r" payment hash, in their group."]
pub(super) fn project_alone(
    engine: &Engine,
    connection: ConnectionId,
    policy: &[NwcReceiptPolicyEntry],
    sink: &mut Sink<'_>,
) -> Result<(), ProjectionError> {
    let mut after: Option<Vec<u8>> = None;
    loop {
        let page = engine
            .store
            .nwc_transactions_page(connection, KeyedRows::Unhashed, after.as_deref(), PAGE)
            .map_err(ProjectionError::SourceStorage)?;
        let Some(last) = page.last() else {
            return Ok(());
        };
        after = Some(last.provider_id.clone());
        for row in &page {
            raise_unkeyed(sink, connection, policy, row)?;
        }
    }
}

#[doc = r" Raises the issue of the transaction with this provider id when it names no payment hash; otherwise"]
#[doc = r" adds its payment-hash keys to `keys` for their group to read it."]
pub(super) fn project_record(
    engine: &Engine,
    connection: ConnectionId,
    policy: &[NwcReceiptPolicyEntry],
    provider_id: &[u8],
    sink: &mut Sink<'_>,
    keys: &mut BTreeSet<Vec<u8>>,
) -> Result<(), ProjectionError> {
    let found = engine
        .store
        .payment_hash_keys_of(connection, NWC_TRANSACTION_ORIGIN, provider_id)
        .map_err(ProjectionError::SourceStorage)?;
    if !found.is_empty() {
        keys.extend(found);
        return Ok(());
    }
    let row = engine
        .store
        .nwc_transaction(connection, provider_id)
        .map_err(ProjectionError::SourceStorage)?;
    row.filter(|row| row.payment_hash.is_none())
        .map_or(Ok(()), |row| raise_unkeyed(sink, connection, policy, &row))
}

#[doc = r" What archived transactions yield in their payment-hash groups: their settlement records,"]
#[doc = r" ordered 1:1 with `provider_ids`."]
pub(super) fn seen_many(
    engine: &Engine,
    connection: ConnectionId,
    policy: &[NwcReceiptPolicyEntry],
    provider_ids: &[Vec<u8>],
) -> Result<Vec<Seen>, ProjectionError> {
    super::seen_by_ids(
        provider_ids,
        MAX_NWC_PAGE_ROWS,
        |chunk| engine.store.nwc_transactions_by_ids(connection, chunk),
        |row| &row.provider_id,
        |row| {
            let fact = decode_nwc_stored_record(&row.record)
                .map_err(|error| storage_error(error.to_string()))?;
            Ok(Seen {
                settled: record(connection, row, fact, policy),
                ..Seen::none()
            })
        },
    )
}

fn event_id(connection: ConnectionId, provider_id: &str) -> String {
    format!("nwc:{connection}:{provider_id}")
}

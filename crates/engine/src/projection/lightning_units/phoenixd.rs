#![doc = r" Native Phoenixd payments read straight from the compact archive."]

use super::Sink;
use crate::Engine;
use crate::projection::archive_materialization::Seen;
use crate::projection::{
    ArchivedJournalIssue, ArchivedJournalIssueKind, ArchivedLightningProjection,
    ArchivedSettlementFact, ArchivedSettlementRecord, ArchivedSettlementRole, ProjectionError,
};
use bitcoin::hex::DisplayHex as _;
use clams_ledger::{Amount, ConnectionId};
use clams_source::{
    EntityKind, EntityStatus, ExactAmount, InvoiceFact, InvoiceSettlementRail, PaymentFact,
    Timestamp,
};
use clams_storage_sqlite::{
    KeyedRows, MAX_PHOENIXD_PAGE_ROWS, PHOENIXD_PAYMENT_ORIGIN, PhoenixdDirection, PhoenixdPayment,
};
use std::collections::BTreeSet;

const UNSUPPORTED: &str = "unsupported Phoenixd record";
const PAGE: usize = 1_000;
const MILLIS_PER_SECOND: u64 = 1_000;

enum Built {
    Record(Box<ArchivedSettlementRecord>),
    Review(String),
}

fn msat(msats: u64) -> ExactAmount {
    ExactAmount::new(Amount::from_msats(msats))
}

fn phoenixd_record_details(record: &[u8]) -> (Option<String>, Option<String>) {
    let value: serde_json::Value = match serde_json::from_slice(record) {
        Ok(value) => value,
        Err(error) => {
            tracing::trace!(%error, "ignoring non-JSON Phoenixd record while reading description");
            return (None, None);
        }
    };
    let field = |name: &str| {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    (field("description"), field("externalId"))
}

fn timestamp(millis: u64) -> Result<Timestamp, String> {
    let seconds =
        i64::try_from(millis.div_euclid(MILLIS_PER_SECOND)).map_err(|error| error.to_string())?;
    let nanos = u32::try_from(
        millis
            .rem_euclid(MILLIS_PER_SECOND)
            .saturating_mul(1_000_000),
    )
    .map_err(|error| error.to_string())?;
    Timestamp::new(seconds, nanos).map_err(|error| error.to_string())
}

fn build(connection: ConnectionId, payment: &PhoenixdPayment) -> Result<Built, String> {
    let id = payment.provider_id.to_lower_hex_string();
    let incoming = payment.direction == PhoenixdDirection::Incoming;
    let direction = if incoming { "incoming" } else { "outgoing" };
    let label = format!("{connection}:phoenixd:{direction}:{id}");
    if !payment.supported {
        return Ok(Built::Review(UNSUPPORTED.to_owned()));
    }
    let (Some(hash), Some(completed), "lightning") = (
        payment.payment_hash,
        payment.completed_at_ms,
        payment.subtype.as_str(),
    ) else {
        return Ok(Built::Review(format!(
            "Phoenixd {direction} payment {id} is not a completed Lightning payment"
        )));
    };
    let completed = timestamp(completed)?;
    let created = timestamp(payment.created_at_ms)?;
    let (description, ext_label) = phoenixd_record_details(&payment.record);
    let (kind, fact) = if incoming {
        let fact = InvoiceFact {
            payment_hash: hash,
            payment_address: None,
            amount: None,
            amount_received: msat(payment.amount_msat),
            created_at: Some(created),
            settled_at: Some(completed),
            status: EntityStatus::Complete,
            settlement_rail: InvoiceSettlementRail::Lightning,
            description,
            label: ext_label,
            htlcs: Vec::new(),
        };
        (
            EntityKind::LightningInvoice,
            ArchivedSettlementFact::Invoice(fact),
        )
    } else {
        let Some(fee) = payment.fees_msat else {
            return Ok(Built::Review(format!(
                "Phoenixd outgoing payment {id} reports no fee"
            )));
        };
        let Some(principal) = payment.amount_msat.checked_sub(fee) else {
            return Ok(Built::Review(format!(
                "Phoenixd outgoing payment {id} reports fees above the amount sent"
            )));
        };
        let fact = PaymentFact {
            payment_index: Some(1),
            payment_hash: hash,
            payment_address: None,
            group_id: None,
            principal: msat(principal),
            fee: msat(fee),
            gross: msat(payment.amount_msat),
            created_at: created,
            completed_at: Some(completed),
            status: EntityStatus::Complete,
            preimage: None,
            payment_request: None,
            description,
            label: ext_label,
            attempts: Vec::new(),
        };
        (
            EntityKind::LightningPayment,
            ArchivedSettlementFact::Payment(fact),
        )
    };
    Ok(Built::Record(Box::new(ArchivedSettlementRecord {
        role: ArchivedSettlementRole::SelectedLightning,
        observation_id: label,
        canonical_entity_id: event_id(connection, payment),
        canonical_kind: kind.as_str().to_owned(),
        source_id: id,
        connection_id: connection.to_string(),
        source_authority: None,
        fact,
    })))
}

fn invalid(error: String) -> ProjectionError {
    ProjectionError::SourceStorage(clams_storage_sqlite::api::StorageError::InvalidInput(error))
}

fn review(
    connection: ConnectionId,
    payment: &PhoenixdPayment,
    detail: String,
) -> ArchivedJournalIssue {
    ArchivedJournalIssue {
        event_id: Some(event_id(connection, payment)),
        observation_id: format!(
            "{connection}:phoenixd:{}",
            payment.provider_id.to_lower_hex_string()
        ),
        kind: ArchivedJournalIssueKind::NeedsReview,
        detail,
        source_authority: None,
    }
}

fn raise_unkeyed(
    sink: &mut Sink<'_>,
    connection: ConnectionId,
    payment: &PhoenixdPayment,
) -> Result<(), ProjectionError> {
    if let Built::Review(detail) = build(connection, payment).map_err(invalid)? {
        sink.issue(connection, &review(connection, payment, detail))?;
    }
    Ok(())
}

#[doc = r" Raises an issue for every payment that names no payment hash and so cannot settle under one. The"]
#[doc = r" rest are read in their payment-hash group."]
pub(super) fn project_alone(
    engine: &Engine,
    connection: ConnectionId,
    sink: &mut Sink<'_>,
) -> Result<(), ProjectionError> {
    let mut after: Option<Vec<u8>> = None;
    loop {
        let page = engine
            .store
            .phoenixd_payments_page(connection, KeyedRows::Unhashed, after.as_deref(), PAGE)
            .map_err(ProjectionError::SourceStorage)?;
        let Some(last) = page.last() else {
            return Ok(());
        };
        after = Some(last.provider_id.clone());
        for payment in &page {
            raise_unkeyed(sink, connection, payment)?;
        }
    }
}

#[doc = r" Raises the issue of the payment with this provider id when it names no payment hash; otherwise adds"]
#[doc = r" its payment-hash keys to `keys` for their group to read it."]
pub(super) fn project_record(
    engine: &Engine,
    connection: ConnectionId,
    provider_id: &[u8],
    sink: &mut Sink<'_>,
    keys: &mut BTreeSet<Vec<u8>>,
) -> Result<(), ProjectionError> {
    let found = engine
        .store
        .payment_hash_keys_of(connection, PHOENIXD_PAYMENT_ORIGIN, provider_id)
        .map_err(ProjectionError::SourceStorage)?;
    if !found.is_empty() {
        keys.extend(found);
        return Ok(());
    }
    let payment = engine
        .store
        .phoenixd_payment(connection, provider_id)
        .map_err(ProjectionError::SourceStorage)?;
    payment
        .filter(|payment| payment.payment_hash.is_none())
        .map_or(Ok(()), |payment| raise_unkeyed(sink, connection, &payment))
}

#[doc = r" What archived payments yield in their payment-hash groups: settlement records when they"]
#[doc = r" settle, otherwise the review issue explaining why they cannot, ordered 1:1 with `provider_ids`."]
pub(super) fn seen_many(
    engine: &Engine,
    connection: ConnectionId,
    provider_ids: &[Vec<u8>],
) -> Result<Vec<Seen>, ProjectionError> {
    super::seen_by_ids(
        provider_ids,
        MAX_PHOENIXD_PAGE_ROWS,
        |chunk| engine.store.phoenixd_payments_by_ids(connection, chunk),
        |payment| &payment.provider_id,
        |payment| match build(connection, payment).map_err(invalid)? {
            Built::Record(record) => Ok(Seen {
                settled: Some(*record),
                ..Seen::none()
            }),
            Built::Review(detail) => Ok(Seen::projected(ArchivedLightningProjection {
                journals: Vec::new(),
                issues: vec![review(connection, payment, detail)],
            })),
        },
    )
}

fn event_id(connection: ConnectionId, payment: &PhoenixdPayment) -> String {
    let direction = if payment.direction == PhoenixdDirection::Incoming {
        "incoming"
    } else {
        "outgoing"
    };
    format!(
        "phoenixd:{connection}:{direction}:{}",
        payment.provider_id.to_lower_hex_string()
    )
}

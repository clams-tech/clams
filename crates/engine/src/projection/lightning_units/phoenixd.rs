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
    KeyedRows, PHOENIXD_PAYMENT_ORIGIN, PhoenixdDirection, PhoenixdPayment,
};
use std::collections::BTreeSet;

const UNSUPPORTED: &str = "unsupported Phoenixd record";
const PAGE: usize = 1_000;
const MSAT_PER_SAT: u64 = 1_000;

enum Built {
    Record(Box<ArchivedSettlementRecord>),
    Review(String),
}

fn msat(sat: u64) -> Result<ExactAmount, String> {
    sat.checked_mul(MSAT_PER_SAT)
        .map(|value| ExactAmount::new(Amount::from_msats(value)))
        .ok_or_else(|| "Phoenixd amount overflows millisatoshis".to_owned())
}

fn timestamp(millis: u64) -> Result<Timestamp, String> {
    let seconds =
        i64::try_from(millis.div_euclid(MSAT_PER_SAT)).map_err(|error| error.to_string())?;
    let nanos = u32::try_from(millis.rem_euclid(MSAT_PER_SAT).saturating_mul(1_000_000))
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
        payment.completed_at,
        payment.subtype.as_str(),
    ) else {
        return Ok(Built::Review(format!(
            "Phoenixd {direction} payment {id} is not a completed Lightning payment"
        )));
    };
    let completed = timestamp(completed)?;
    let created = timestamp(payment.created_at)?;
    let (kind, fact) = if incoming {
        let fact = InvoiceFact {
            payment_hash: hash,
            payment_address: None,
            amount: None,
            amount_received: msat(payment.amount_sat)?,
            created_at: Some(created),
            settled_at: Some(completed),
            status: EntityStatus::Complete,
            settlement_rail: InvoiceSettlementRail::Lightning,
            description: None,
            htlcs: Vec::new(),
        };
        (
            EntityKind::LightningInvoice,
            ArchivedSettlementFact::Invoice(fact),
        )
    } else {
        let Some(fee) = payment.fees_sat else {
            return Ok(Built::Review(format!(
                "Phoenixd outgoing payment {id} reports no fee"
            )));
        };
        let Some(principal) = payment.amount_sat.checked_sub(fee) else {
            return Ok(Built::Review(format!(
                "Phoenixd outgoing payment {id} reports fees above the amount sent"
            )));
        };
        let fact = PaymentFact {
            payment_index: Some(1),
            payment_hash: hash,
            payment_address: None,
            group_id: None,
            principal: msat(principal)?,
            fee: msat(fee)?,
            gross: msat(payment.amount_sat)?,
            created_at: created,
            completed_at: Some(completed),
            status: EntityStatus::Complete,
            preimage: None,
            payment_request: None,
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

#[doc = r" What one archived payment yields in its payment-hash group: its settlement record when it settles,"]
#[doc = r" otherwise the review issue that says why it cannot."]
pub(super) fn seen(
    engine: &Engine,
    connection: ConnectionId,
    provider_id: &[u8],
) -> Result<Seen, ProjectionError> {
    let Some(payment) = engine
        .store
        .phoenixd_payment(connection, provider_id)
        .map_err(ProjectionError::SourceStorage)?
    else {
        return Ok(Seen::none());
    };
    Ok(match build(connection, &payment).map_err(invalid)? {
        Built::Record(record) => Seen {
            settled: Some(*record),
            ..Seen::none()
        },
        Built::Review(detail) => Seen::projected(ArchivedLightningProjection {
            journals: Vec::new(),
            issues: vec![review(connection, &payment, detail)],
        }),
    })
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

#![doc = r" Exact protobuf decoding of one LND gRPC `Invoice` row."]

use super::super::{
    Amount, DecodedFact, DecodedRecord, EntityStatus, ExactAmount, InvoiceFact, InvoiceHtlcFact,
    InvoiceSettlementRail, NormalizeError, SourceLimits, SourceOrdering, SourceRecordId, Timestamp,
    enforce_limit, invalid, invalid_caused, validate_decoder_version,
};
use super::identity::scan_invoice_row;
use super::{DATASET, PROTOCOL};
use crate::Cause;
use lnd_rs::proto::lnrpc::invoice::InvoiceState;
use lnd_rs::proto::lnrpc::{Invoice, InvoiceHtlc, InvoiceHtlcState};
use prost::Message;
use std::collections::BTreeMap;

#[doc = r" Decodes one retained LND gRPC `Invoice` row under one explicit offline"]
#[doc = r" decoder contract."]
#[doc = r""]
#[doc = r" The bytes are exact `lnrpc.Invoice` protobuf message bytes. The gRPC"]
#[doc = r" transport binding — source version, dataset, payload encoding, and"]
#[doc = r" normalization profile — is enforced by the caller on the retained"]
#[doc = r" envelope; this decoder owns the wire contract and the shared LND invoice"]
#[doc = r" semantics."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] when the decoder version is unsupported, the"]
#[doc = r" bound is exceeded, or the row is structurally or semantically invalid."]
pub fn decode_lnd_grpc_invoice_record(
    bytes: &[u8],
    decoder_version: u32,
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    validate_decoder_version(decoder_version)?;
    enforce_limit("payload", bytes.len(), limits.max_payload_bytes)?;
    decode_row(bytes, limits)
}

#[doc = r" Decodes one LND gRPC `Invoice` row using the shared LND invoice semantics."]
pub(super) fn decode_row(
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    let identity = scan_invoice_row(bytes)?;
    let invoice = Invoice::decode(bytes).map_err(|error| {
        invalid_caused(
            PROTOCOL,
            DATASET,
            "invalid LND invoice protobuf wire",
            Cause::from(error),
        )
    })?;
    let add_index = identity.add_index;
    if add_index == 0 {
        return Err(invalid(PROTOCOL, DATASET, "add_index must be positive"));
    }
    let payment_hash = bytes_field(&invoice.r_hash, "r_hash")?;
    let entity_status = lnd_invoice_status(invoice.state)?;
    reject_amp(&invoice)?;
    enforce_limit(
        "nested records",
        active_invoice_htlc_count(&invoice.htlcs),
        u64::try_from(limits.max_edges).unwrap_or(u64::MAX),
    )?;
    let created_at = proto_seconds(invoice.creation_date)?;
    let settle_index = if invoice.settle_index != 0 {
        Some(invoice.settle_index)
    } else {
        None
    };
    let (settled_at, amount_received) = decode_settlement(
        entity_status,
        settle_index,
        proto_seconds(invoice.settle_date)?,
        invoice.amt_paid_msat,
    )?;
    let amount = requested_amount(invoice.value_msat)?;
    let payment_address = if invoice.payment_addr.is_empty() {
        None
    } else {
        Some(bytes_field(&invoice.payment_addr, "payment_addr")?)
    };
    let description = if invoice.memo.is_empty() {
        None
    } else {
        Some(invoice.memo)
    };
    let htlcs = unique_htlcs(&invoice.htlcs)?;
    Ok(DecodedRecord {
        source_id: SourceRecordId::new(&format!("lnd-invoice-index:{add_index}"))?,
        source_order: Some(SourceOrdering::Monotonic(settle_index.unwrap_or(0))),
        source_event_time: settled_at.or(created_at),
        fact: DecodedFact::Invoice(InvoiceFact {
            payment_hash,
            payment_address,
            amount,
            amount_received,
            created_at,
            settled_at,
            status: entity_status,
            settlement_rail: InvoiceSettlementRail::Lightning,
            description,
            label: None,
            htlcs,
        }),
    })
}

#[doc = "Counts invoice HTLCs that are not canceled. Canceled HTLCs have no accounting effect."]
fn active_invoice_htlc_count(htlcs: &[InvoiceHtlc]) -> usize {
    htlcs
        .iter()
        .filter(|htlc| htlc.state != i32::from(InvoiceHtlcState::Canceled))
        .count()
}

#[doc = r" Rejects AMP aggregates and AMP evidence inside a non-AMP invoice."]
fn reject_amp(invoice: &Invoice) -> Result<(), NormalizeError> {
    if invoice.is_amp {
        return Err(NormalizeError::UnsupportedRecord {
            protocol: PROTOCOL,
            dataset: DATASET,
            detail: "AMP invoice aggregate",
        });
    }
    if !invoice.amp_invoice_state.is_empty() || invoice.htlcs.iter().any(|htlc| htlc.amp.is_some())
    {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "non-AMP invoice contains AMP evidence",
        ));
    }
    Ok(())
}

#[doc = r" Returns the requested amount, absent when zero and rejected when negative."]
fn requested_amount(value_msat: i64) -> Result<Option<ExactAmount>, NormalizeError> {
    if value_msat < 0 {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "invalid millisatoshi amount value_msat",
        ));
    }
    Ok(if value_msat != 0 {
        Some(ExactAmount::new(Amount::from_msats(
            u64::try_from(value_msat).unwrap_or(u64::MAX),
        )))
    } else {
        None
    })
}

#[doc = r" Decodes HTLCs keyed by identity, collapsing exact repeats and rejecting conflicts."]
fn unique_htlcs(htlcs: &[InvoiceHtlc]) -> Result<Vec<InvoiceHtlcFact>, NormalizeError> {
    let mut htlcs_by_id = BTreeMap::new();
    for htlc in htlcs {
        let fact = decode_invoice_htlc(htlc)?;
        let key = (fact.channel_id.clone(), fact.htlc_index, fact.amp_set_id);
        if let Some(previous) = htlcs_by_id.insert(key, fact.clone())
            && previous != fact
        {
            return Err(invalid(
                PROTOCOL,
                DATASET,
                &format!("conflicting invoice htlc_index {}", fact.htlc_index),
            ));
        }
    }
    Ok(htlcs_by_id.into_values().collect())
}

#[doc = r" Validates settlement evidence against the invoice status and returns the"]
#[doc = r" settlement time (settled rows only) and the exact received amount."]
fn decode_settlement(
    status: EntityStatus,
    settle_index: Option<u64>,
    settle_date: Option<Timestamp>,
    amt_paid_msat: i64,
) -> Result<(Option<Timestamp>, ExactAmount), NormalizeError> {
    if amt_paid_msat < 0 {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "invalid millisatoshi amount amt_paid_msat",
        ));
    }
    let amount_received = ExactAmount::new(Amount::from_msats(
        u64::try_from(amt_paid_msat).unwrap_or(u64::MAX),
    ));
    if status != EntityStatus::Complete {
        if settle_index.is_some() || settle_date.is_some() {
            return Err(invalid(
                PROTOCOL,
                DATASET,
                "unsettled invoice has settlement evidence",
            ));
        }
        return Ok((None, amount_received));
    }
    if settle_index.is_none() {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "settled invoice lacks positive settle_index",
        ));
    }
    let settled_at = settle_date
        .filter(|timestamp| timestamp.seconds() > 0)
        .ok_or_else(|| {
            invalid(
                PROTOCOL,
                DATASET,
                "settled invoice lacks positive settle_date",
            )
        })?;
    if amount_received == ExactAmount::new(Amount::from_msats(0)) {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "settled invoice lacks positive amt_paid_msat",
        ));
    }
    Ok((Some(settled_at), amount_received))
}

fn decode_invoice_htlc(htlc: &InvoiceHtlc) -> Result<InvoiceHtlcFact, NormalizeError> {
    let (amp_set_id, amp_child_index) = match &htlc.amp {
        Some(amp) => (
            if amp.set_id.is_empty() {
                None
            } else {
                Some(bytes_field(&amp.set_id, "set_id")?)
            },
            if amp.child_index != 0 {
                Some(amp.child_index)
            } else {
                None
            },
        ),
        None => (None, None),
    };
    let status = lnd_htlc_status(htlc.state)?;
    Ok(InvoiceHtlcFact {
        channel_id: htlc.chan_id.to_string(),
        htlc_index: htlc.htlc_index,
        amount: ExactAmount::new(Amount::from_msats(htlc.amt_msat)),
        mpp_total_amount: if htlc.mpp_total_amt_msat != 0 {
            Some(ExactAmount::new(Amount::from_msats(
                htlc.mpp_total_amt_msat,
            )))
        } else {
            None
        },
        amp_set_id,
        amp_child_index,
        accepted_at: proto_seconds(htlc.accept_time)?,
        resolved_at: proto_seconds(htlc.resolve_time)?,
        status,
    })
}

#[doc = r" Maps the LND `Invoice` state enum to the shared entity status."]
fn lnd_invoice_status(state: i32) -> Result<EntityStatus, NormalizeError> {
    if state == i32::from(InvoiceState::Open) || state == i32::from(InvoiceState::Accepted) {
        Ok(EntityStatus::Pending)
    } else if state == i32::from(InvoiceState::Settled) {
        Ok(EntityStatus::Complete)
    } else if state == i32::from(InvoiceState::Canceled) {
        Ok(EntityStatus::Failed)
    } else {
        Err(invalid(
            PROTOCOL,
            DATASET,
            &format!("unknown state {state}"),
        ))
    }
}

#[doc = r" Maps the LND `InvoiceHtlc` state enum to the shared entity status."]
fn lnd_htlc_status(state: i32) -> Result<EntityStatus, NormalizeError> {
    if state == i32::from(InvoiceHtlcState::Settled) {
        Ok(EntityStatus::Complete)
    } else if state == i32::from(InvoiceHtlcState::Canceled) {
        Ok(EntityStatus::Failed)
    } else if state == i32::from(InvoiceHtlcState::Accepted) {
        Ok(EntityStatus::Pending)
    } else {
        Err(invalid(
            PROTOCOL,
            DATASET,
            &format!("unknown htlc state {state}"),
        ))
    }
}

#[doc = r" Maps a proto3 seconds field: `0` means absent."]
fn proto_seconds(value: i64) -> Result<Option<Timestamp>, NormalizeError> {
    if value == 0 {
        Ok(None)
    } else {
        Timestamp::new(value, 0)
            .map(Some)
            .map_err(NormalizeError::from)
    }
}

fn bytes_field(bytes: &[u8], field: &str) -> Result<[u8; 32], NormalizeError> {
    bytes.try_into().map_err(|error| {
        invalid_caused(
            PROTOCOL,
            DATASET,
            &format!("invalid 32-byte {field}"),
            Cause::from(error),
        )
    })
}

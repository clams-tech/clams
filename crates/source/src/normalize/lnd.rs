#![doc = "Normalization of LND forwards."]
use super::{
    Amount, DatasetKind, DecodedFact, DecodedRecord, EntityStatus, ExactAmount, ForwardFact,
    InvoiceFact, InvoiceSettlementRail, Map, NormalizeError, SourceLimits, SourceOrdering,
    SourceProtocol, SourceRecordId, Value, decode_lnd_invoice_htlcs, decoder_description,
    hash_field, invalid, optional_hash_field, optional_msat_field, optional_timestamp,
    optional_u64, status, timestamp_from_nanos, u64_field,
};

pub(super) fn decode_lnd_forward(
    object: &Map<String, Value>,
) -> Result<DecodedRecord, NormalizeError> {
    let protocol = SourceProtocol::Lnd;
    let dataset = DatasetKind::Forwards;
    let (source_id, timestamp_ns, settled_at) = lnd_forward_identity(object)?;
    let incoming_channel = positive_native_u64(object, "chan_id_in")?.to_string();
    let outgoing_channel = positive_native_u64(object, "chan_id_out")?.to_string();
    let in_msat = native_forward_amount(object, "amt_in_msat", true)?;
    let out_msat = native_forward_amount(object, "amt_out_msat", true)?;
    let fee_msat = native_forward_amount(object, "fee_msat", false)?;
    let amount_in = ExactAmount::new(Amount::from_msats(in_msat));
    let amount_out = ExactAmount::new(Amount::from_msats(out_msat));
    let fee = ExactAmount::new(Amount::from_msats(fee_msat));
    let incoming_htlc_id = optional_u64(object, "incoming_htlc_id", protocol, dataset)?;
    let outgoing_htlc_id = optional_u64(object, "outgoing_htlc_id", protocol, dataset)?;
    if incoming_htlc_id.is_some() != outgoing_htlc_id.is_some() {
        return Err(invalid(
            protocol,
            dataset,
            "forward HTLC IDs must be paired",
        ));
    }
    validate_deprecated_forward_fields(object, timestamp_ns, in_msat, out_msat, fee_msat)?;
    Ok(DecodedRecord {
        source_id,
        source_order: Some(SourceOrdering::Monotonic(timestamp_ns)),
        source_event_time: Some(settled_at),
        fact: DecodedFact::Forward(ForwardFact {
            incoming_channel,
            outgoing_channel,
            incoming_htlc_id,
            outgoing_htlc_id,
            amount_in,
            amount_out,
            fee,
            received_at: None,
            resolved_at: Some(settled_at),
            status: EntityStatus::Complete,
        }),
    })
}

fn native_forward_amount(
    object: &Map<String, Value>,
    field: &'static str,
    positive: bool,
) -> Result<u64, NormalizeError> {
    let value = u64_field(object, field, SourceProtocol::Lnd, DatasetKind::Forwards)?;
    if positive && value == 0 {
        return Err(invalid(
            SourceProtocol::Lnd,
            DatasetKind::Forwards,
            &format!("invalid native forwarding amount {field}"),
        ));
    }
    Ok(value)
}

pub(super) fn lnd_forward_identity(
    object: &Map<String, Value>,
) -> Result<(SourceRecordId, u64, crate::Timestamp), NormalizeError> {
    let protocol = SourceProtocol::Lnd;
    let dataset = DatasetKind::Forwards;
    let timestamp_ns = u64_field(object, "timestamp_ns", protocol, dataset)?;
    if timestamp_ns == 0 || i64::try_from(timestamp_ns).is_err() {
        return Err(invalid(
            protocol,
            dataset,
            "timestamp_ns must be a positive signed Unix nanosecond",
        ));
    }
    Ok((
        SourceRecordId::new(&format!("lnd-forward-timestamp-ns:{timestamp_ns}"))?,
        timestamp_ns,
        timestamp_from_nanos(timestamp_ns)?,
    ))
}

fn positive_native_u64(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<u64, NormalizeError> {
    let value = u64_field(object, field, SourceProtocol::Lnd, DatasetKind::Forwards)?;
    if value == 0 {
        return Err(invalid(
            SourceProtocol::Lnd,
            DatasetKind::Forwards,
            &format!("{field} must be positive"),
        ));
    }
    Ok(value)
}

fn validate_deprecated_forward_fields(
    object: &Map<String, Value>,
    timestamp_ns: u64,
    amount_in_msat: u64,
    amount_out_msat: u64,
    fee_msat: u64,
) -> Result<(), NormalizeError> {
    let protocol = SourceProtocol::Lnd;
    let dataset = DatasetKind::Forwards;
    for (field, expected) in [
        ("timestamp", timestamp_ns / 1_000_000_000),
        ("amt_in", amount_in_msat / 1_000),
        ("amt_out", amount_out_msat / 1_000),
        ("fee", fee_msat / 1_000),
    ] {
        if let Some(actual) = optional_u64(object, field, protocol, dataset)?
            && actual != expected
        {
            return Err(invalid(
                protocol,
                dataset,
                &format!("deprecated {field} contradicts millisatoshi evidence"),
            ));
        }
    }
    Ok(())
}

pub(super) fn decode_lnd_invoice(
    object: &Map<String, Value>,
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    let protocol = SourceProtocol::Lnd;
    let dataset = DatasetKind::Invoices;
    let add_index = u64_field(object, "add_index", protocol, dataset)?;
    if add_index == 0 {
        return Err(invalid(protocol, dataset, "add_index must be positive"));
    }
    let hash = hash_field(object, "r_hash", protocol, dataset)?;
    let entity_status = status(
        object,
        protocol,
        dataset,
        &[
            ("SETTLED", EntityStatus::Complete),
            ("OPEN", EntityStatus::Pending),
            ("ACCEPTED", EntityStatus::Pending),
            ("CANCELED", EntityStatus::Failed),
        ],
    )?;
    if lnd_is_amp(object)? {
        return Err(NormalizeError::UnsupportedRecord {
            protocol,
            dataset,
            detail: "AMP invoice aggregate",
        });
    }
    let created_at = optional_timestamp(object, "creation_date", protocol, dataset)?;
    let settle_index = optional_u64(object, "settle_index", protocol, dataset)?;
    let (settled_at, amount_received) =
        validated_lnd_settlement(object, entity_status, settle_index)?;
    let zero = ExactAmount::new(Amount::from_msats(0));
    let amount = lnd_invoice_msat(object, "value_msat")?.filter(|amount| *amount != zero);
    let htlcs = decode_lnd_invoice_htlcs(object, protocol, dataset, limits)?;
    Ok(DecodedRecord {
        source_id: SourceRecordId::new(&format!("lnd-invoice-index:{add_index}"))?,

        source_order: Some(SourceOrdering::Monotonic(settle_index.unwrap_or(0))),
        source_event_time: settled_at.or(created_at),
        fact: DecodedFact::Invoice(InvoiceFact {
            payment_hash: hash,
            payment_address: optional_hash_field(object, "payment_addr", protocol, dataset)?,
            amount,
            amount_received,
            created_at,
            settled_at,
            status: entity_status,
            settlement_rail: InvoiceSettlementRail::Lightning,
            description: decoder_description(object, &["memo"]),
            label: None,
            htlcs,
        }),
    })
}

fn lnd_is_amp(object: &Map<String, Value>) -> Result<bool, NormalizeError> {
    let is_amp = match object.get("is_amp") {
        Some(Value::Bool(value)) => Ok(*value),
        None => Ok(false),
        _ => Err(invalid(
            SourceProtocol::Lnd,
            DatasetKind::Invoices,
            "invalid boolean is_amp",
        )),
    }?;
    if !is_amp && has_inconsistent_amp_evidence(object)? {
        return Err(invalid(
            SourceProtocol::Lnd,
            DatasetKind::Invoices,
            "non-AMP invoice contains AMP evidence",
        ));
    }
    Ok(is_amp)
}

fn has_inconsistent_amp_evidence(object: &Map<String, Value>) -> Result<bool, NormalizeError> {
    let protocol = SourceProtocol::Lnd;
    let dataset = DatasetKind::Invoices;
    let amp_states = match object.get("amp_invoice_state") {
        None => false,
        Some(Value::Object(states)) => !states.is_empty(),
        _ => return Err(invalid(protocol, dataset, "invalid amp_invoice_state map")),
    };
    let amp_htlc = object
        .get("htlcs")
        .and_then(Value::as_array)
        .is_some_and(|htlcs| {
            htlcs.iter().any(|htlc| {
                htlc.as_object()
                    .and_then(|value| value.get("amp"))
                    .is_some_and(|amp| !amp.is_null())
            })
        });
    Ok(amp_states || amp_htlc)
}

fn validated_lnd_settlement(
    object: &Map<String, Value>,
    entity_status: EntityStatus,
    settle_index: Option<u64>,
) -> Result<(Option<crate::Timestamp>, ExactAmount), NormalizeError> {
    let protocol = SourceProtocol::Lnd;
    let dataset = DatasetKind::Invoices;
    let native_settled_at = optional_timestamp(object, "settle_date", protocol, dataset)?;
    let amount_received = lnd_invoice_msat(object, "amt_paid_msat")?.ok_or_else(|| {
        invalid(
            protocol,
            dataset,
            "missing millisatoshi amount amt_paid_msat",
        )
    })?;
    let zero = ExactAmount::new(Amount::from_msats(0));
    let settled_at = if entity_status == EntityStatus::Complete {
        if settle_index.unwrap_or(0) == 0 {
            return Err(invalid(
                protocol,
                dataset,
                "settled invoice lacks positive settle_index",
            ));
        }
        let timestamp = native_settled_at
            .filter(|timestamp| timestamp.seconds() > 0)
            .ok_or_else(|| {
                invalid(
                    protocol,
                    dataset,
                    "settled invoice lacks positive settle_date",
                )
            })?;
        if amount_received == zero {
            return Err(invalid(
                protocol,
                dataset,
                "settled invoice lacks positive amt_paid_msat",
            ));
        }
        Some(timestamp)
    } else {
        if settle_index.unwrap_or(0) != 0
            || native_settled_at.is_some_and(|timestamp| timestamp.seconds() != 0)
        {
            return Err(invalid(
                protocol,
                dataset,
                "unsettled invoice has settlement evidence",
            ));
        }
        None
    };
    Ok((settled_at, amount_received))
}

fn lnd_invoice_msat(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<ExactAmount>, NormalizeError> {
    let protocol = SourceProtocol::Lnd;
    let dataset = DatasetKind::Invoices;
    let amount = optional_msat_field(object, field, protocol, dataset)?;
    let maximum = Amount::from_msats(i64::MAX.unsigned_abs()).value();
    if amount.is_some_and(|value| value.into_amount().value() > maximum) {
        return Err(invalid(
            protocol,
            dataset,
            &format!("millisatoshi amount {field} exceeds native int64"),
        ));
    }
    Ok(amount)
}

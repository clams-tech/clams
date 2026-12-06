#![doc = "Normalization of Core Lightning forwards and payments."]
use super::{
    Amount, DatasetKind, DecodedFact, DecodedRecord, EntityStatus, ExactAmount, ForwardFact,
    InvoiceFact, InvoiceSettlementRail, Map, NormalizeError, ObservedPaymentPartFact,
    SourceOrdering, SourceProtocol, SourceRecordId, Value, cln_invoice_source_id,
    decoder_description, hash_field, invalid, invalid_caused, msat_field, optional_hash_field,
    optional_msat_field, optional_timestamp, optional_u64, status, text_field, timestamp_field,
};
use crate::Cause;
use bitcoin::hashes::Hash as _;

pub(super) fn decode_cln_forward(
    object: &Map<String, Value>,
) -> Result<DecodedRecord, NormalizeError> {
    let protocol = SourceProtocol::Cln;
    let dataset = DatasetKind::Forwards;
    let incoming_channel = text_field(object, "in_channel", protocol, dataset)?;
    let outgoing_channel = text_field(object, "out_channel", protocol, dataset)?;
    let incoming_htlc_id = optional_u64(object, "in_htlc_id", protocol, dataset)?;
    let outgoing_htlc_id = optional_u64(object, "out_htlc_id", protocol, dataset)?;
    let created_index = optional_u64(object, "created_index", protocol, dataset)?
        .filter(|index| *index > 0)
        .ok_or_else(|| invalid(protocol, dataset, "invalid positive created_index"))?;
    let updated_index = optional_u64(object, "updated_index", protocol, dataset)?;
    let received_at = timestamp_field(object, "received_time", protocol, dataset)?;
    let amount_in = msat_field(object, "in_msat", protocol, dataset)?;
    let amount_out = msat_field(object, "out_msat", protocol, dataset)?;
    let fee = msat_field(object, "fee_msat", protocol, dataset)?;
    let entity_status = status(
        object,
        protocol,
        dataset,
        &[
            ("settled", EntityStatus::Complete),
            ("offered", EntityStatus::Pending),
            ("failed", EntityStatus::Failed),
            ("local_failed", EntityStatus::Failed),
        ],
    )?;
    let resolved_at = match entity_status {
        EntityStatus::Complete => {
            Some(timestamp_field(object, "resolved_time", protocol, dataset)?)
        }
        EntityStatus::Pending
        | EntityStatus::Failed
        | EntityStatus::Unresolved
        | EntityStatus::Absent => optional_timestamp(object, "resolved_time", protocol, dataset)?,
    };
    let source_id = SourceRecordId::new(&format!("cln-forward-index:{created_index}"))?;
    Ok(DecodedRecord {
        source_id,
        source_order: Some(cln_update_order(updated_index)),
        source_event_time: Some(received_at),
        fact: DecodedFact::Forward(ForwardFact {
            incoming_channel,
            outgoing_channel,
            incoming_htlc_id,
            outgoing_htlc_id,
            amount_in,
            amount_out,
            fee,
            received_at: Some(received_at),
            resolved_at,
            status: entity_status,
        }),
    })
}

pub(super) fn decode_cln_payment(
    object: &Map<String, Value>,
) -> Result<DecodedRecord, NormalizeError> {
    let protocol = SourceProtocol::Cln;
    let dataset = DatasetKind::Payments;
    let hash = cln_hash(object, "payment_hash")?;
    let group_id = required_cln_u64(object, "groupid")?;
    let part_id = optional_cln_u64(object, "partid")?.unwrap_or(0);
    let created_index = required_cln_u64(object, "created_index")?;
    if created_index == 0 {
        return Err(invalid(protocol, dataset, "created_index must be positive"));
    }
    let updated_index = optional_u64(object, "updated_index", protocol, dataset)?;
    let principal = optional_msat_field(object, "amount_msat", protocol, dataset)?;
    let amount_sent = msat_field(object, "amount_sent_msat", protocol, dataset)?;
    if let Some(principal) = principal {
        amount_sent
            .into_amount()
            .checked_sub(principal.into_amount())?;
    }
    let created_at = timestamp_field(object, "created_at", protocol, dataset)?;
    let entity_status = status(
        object,
        protocol,
        dataset,
        &[
            ("complete", EntityStatus::Complete),
            ("pending", EntityStatus::Pending),
            ("failed", EntityStatus::Failed),
        ],
    )?;
    let completed_at = payment_completion(object, entity_status)?;
    let preimage = payment_preimage(object, entity_status)?;
    Ok(DecodedRecord {
        source_id: SourceRecordId::new(&format!("cln-payment-index:{created_index}"))?,
        source_order: Some(cln_update_order(updated_index)),
        source_event_time: completed_at.or(Some(created_at)),
        fact: DecodedFact::PaymentPart(ObservedPaymentPartFact {
            created_index,
            payment_hash: hash,
            group_id,
            part_id,
            principal,
            amount_sent,
            created_at,
            completed_at,
            status: entity_status,
            preimage,
            description: decoder_description(object, &["description", "bolt11", "bolt12"]),
            label: decoder_description(object, &["label"]),
        }),
    })
}

fn payment_completion(
    object: &Map<String, Value>,
    status: EntityStatus,
) -> Result<Option<super::Timestamp>, NormalizeError> {
    let completed = optional_timestamp(
        object,
        "completed_at",
        SourceProtocol::Cln,
        DatasetKind::Payments,
    )?;
    if status == EntityStatus::Complete && completed.is_none() {
        return Err(invalid(
            SourceProtocol::Cln,
            DatasetKind::Payments,
            "complete payment part requires completed_at",
        ));
    }
    Ok(completed)
}

fn payment_preimage(
    object: &Map<String, Value>,
    status: EntityStatus,
) -> Result<Option<[u8; 32]>, NormalizeError> {
    let preimage = object
        .get("payment_preimage")
        .map(|_| cln_hash(object, "payment_preimage"))
        .transpose()?;
    if status == EntityStatus::Complete && preimage.is_none() {
        return Err(invalid(
            SourceProtocol::Cln,
            DatasetKind::Payments,
            "complete payment part requires payment_preimage",
        ));
    }
    Ok(preimage)
}

fn required_cln_u64(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<u64, NormalizeError> {
    object.get(field).and_then(Value::as_u64).ok_or_else(|| {
        invalid(
            SourceProtocol::Cln,
            DatasetKind::Payments,
            &format!("missing native integer {field}"),
        )
    })
}

fn optional_cln_u64(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<u64>, NormalizeError> {
    match object.get(field) {
        None => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or_else(|| {
            invalid(
                SourceProtocol::Cln,
                DatasetKind::Payments,
                &format!("invalid native integer {field}"),
            )
        }),
    }
}

fn cln_hash(object: &Map<String, Value>, field: &'static str) -> Result<[u8; 32], NormalizeError> {
    let text = object.get(field).and_then(Value::as_str).ok_or_else(|| {
        invalid(
            SourceProtocol::Cln,
            DatasetKind::Payments,
            &format!("missing 32-byte hex {field}"),
        )
    })?;
    if text.len() != 64 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid(
            SourceProtocol::Cln,
            DatasetKind::Payments,
            &format!("invalid 32-byte hex {field}"),
        ));
    }
    crate::bytes32::decode_hex(text).ok_or_else(|| {
        invalid(
            SourceProtocol::Cln,
            DatasetKind::Payments,
            &format!("invalid 32-byte hex {field}"),
        )
    })
}

pub(super) fn decode_cln_invoice(
    object: &Map<String, Value>,
) -> Result<DecodedRecord, NormalizeError> {
    let protocol = SourceProtocol::Cln;
    let dataset = DatasetKind::Invoices;
    let label_text = text_field(object, "label", protocol, dataset)?;
    let label = (!label_text.is_empty()).then_some(label_text);
    let hash = hash_field(object, "payment_hash", protocol, dataset)?;
    let source_id = cln_invoice_source_id(object)?;
    let updated_index = optional_u64(object, "updated_index", protocol, dataset)?;
    optional_u64(object, "pay_index", protocol, dataset)?;
    let entity_status = status(
        object,
        protocol,
        dataset,
        &[
            ("paid", EntityStatus::Complete),
            ("unpaid", EntityStatus::Pending),
            ("expired", EntityStatus::Failed),
        ],
    )?;
    let settled_at = optional_timestamp(object, "paid_at", protocol, dataset)?;
    let created_at = optional_timestamp(object, "created_at", protocol, dataset)?;
    let payment_address = optional_hash_field(object, "payment_address", protocol, dataset)?;
    let amount = optional_msat_field(object, "amount_msat", protocol, dataset)?;
    let amount_received = optional_msat_field(object, "amount_received_msat", protocol, dataset)?;
    let amount_received = match (entity_status, amount_received) {
        (EntityStatus::Complete, None) => {
            return Err(invalid(
                protocol,
                dataset,
                "missing millisatoshi amount amount_received_msat",
            ));
        }
        (_, Some(amount)) => amount,
        (_, None) => ExactAmount::new(Amount::from_msats(0)),
    };
    let description = decoder_description(object, &["description"]);
    let (settlement_rail, settled_at) =
        cln_invoice_rail(object, entity_status, amount_received, settled_at)?;
    Ok(DecodedRecord {
        source_id,
        source_order: Some(cln_update_order(updated_index)),
        source_event_time: settled_at.or(created_at),
        fact: DecodedFact::Invoice(InvoiceFact {
            payment_hash: hash,
            payment_address,
            amount,
            amount_received,
            created_at,
            settled_at,
            status: entity_status,
            settlement_rail,
            description,
            label,
            htlcs: Vec::new(),
        }),
    })
}

fn cln_invoice_rail(
    object: &Map<String, Value>,
    status: EntityStatus,
    amount_received: ExactAmount,
    settled_at: Option<super::Timestamp>,
) -> Result<(InvoiceSettlementRail, Option<super::Timestamp>), NormalizeError> {
    let protocol = SourceProtocol::Cln;
    let dataset = DatasetKind::Invoices;
    let Some(value) = object.get("paid_outpoint") else {
        return Ok((InvoiceSettlementRail::Lightning, settled_at));
    };
    if value.is_null() {
        return Ok((InvoiceSettlementRail::Lightning, settled_at));
    }
    let outpoint = value
        .as_object()
        .ok_or_else(|| invalid(protocol, dataset, "invalid paid_outpoint object"))?;
    if outpoint.len() != 2 || !outpoint.contains_key("txid") || !outpoint.contains_key("outnum") {
        return Err(invalid(
            protocol,
            dataset,
            "paid_outpoint must contain exactly txid and outnum",
        ));
    }
    let txid = text_field(outpoint, "txid", protocol, dataset)?;
    if txid.len() != 64 {
        return Err(invalid(protocol, dataset, "invalid paid_outpoint txid"));
    }
    let parsed_txid = txid.parse::<bitcoin::Txid>().map_err(|error| {
        invalid_caused(
            protocol,
            dataset,
            "invalid paid_outpoint txid",
            Cause::from(error),
        )
    })?;
    if parsed_txid.to_string() != txid {
        return Err(invalid(
            protocol,
            dataset,
            "paid_outpoint txid is not canonical lowercase hex",
        ));
    }
    let outnum = outpoint
        .get("outnum")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid(protocol, dataset, "invalid paid_outpoint outnum"))?;
    let output_index = u32::try_from(outnum).map_err(|error| {
        invalid_caused(
            protocol,
            dataset,
            "paid_outpoint outnum exceeds u32",
            Cause::from(error),
        )
    })?;
    if status != EntityStatus::Complete {
        return Err(invalid(
            protocol,
            dataset,
            "paid_outpoint requires paid status",
        ));
    }
    let paid_at = object
        .get("paid_at")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            invalid(
                protocol,
                dataset,
                "paid_outpoint requires native u64 paid_at",
            )
        })?;
    let paid_at_seconds = i64::try_from(paid_at).map_err(|error| {
        invalid_caused(
            protocol,
            dataset,
            "paid_outpoint paid_at exceeds timestamp",
            Cause::from(error),
        )
    })?;
    let paid_at = super::Timestamp::new(paid_at_seconds, 0).map_err(|error| {
        invalid_caused(
            protocol,
            dataset,
            "paid_outpoint paid_at exceeds timestamp",
            Cause::from(error),
        )
    })?;
    let received = amount_received.into_amount().value();
    if received.is_zero() || !received.fract().is_zero() {
        return Err(invalid(
            protocol,
            dataset,
            "paid_outpoint requires paid_at and a positive whole-satoshi received amount",
        ));
    }
    Ok((
        InvoiceSettlementRail::Onchain {
            paid_outpoint: super::OnchainOutpointFact {
                txid: parsed_txid.to_byte_array(),
                output_index,
            },
        },
        Some(paid_at),
    ))
}

pub(super) fn cln_update_order(updated_index: Option<u64>) -> SourceOrdering {
    SourceOrdering::Monotonic(updated_index.unwrap_or(0))
}

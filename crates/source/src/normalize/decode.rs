#![doc = "Decoding of native records into normalized objects."]
use super::{
    DatasetKind, DecodedRecord, Map, NormalizeError, SourceLimits, SourceProtocol, Value,
    check_decoded_cardinality, decode_channel, decode_cln_forward, decode_cln_invoice,
    decode_cln_payment, decode_lnd_forward, decode_lnd_invoice, decode_lnd_payment,
    decode_transaction, enforce_limit, json_object,
};
use crate::Cause;
use crate::{OriginalPayload, RecordEncoding, SourceOrdering, SourceRecordId};

#[doc = r" Decodes one supported CLN or LND record from its original JSON bytes."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] when the bound is exceeded or the record violates"]
#[doc = r" the selected protocol dataset schema."]
pub fn decode_record(
    protocol: SourceProtocol,
    dataset: DatasetKind,
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    enforce_limit("payload", bytes.len(), limits.max_payload_bytes)?;
    let object = json_object(bytes, protocol, dataset)?;
    check_decoded_cardinality(protocol, dataset, &object, limits)?;
    decode_object(protocol, dataset, &object, bytes, limits)
}

pub(super) fn decode_object(
    protocol: SourceProtocol,
    dataset: DatasetKind,
    object: &Map<String, Value>,
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    match protocol {
        SourceProtocol::Nwc => Err(super::nwc_payment::unsupported_unbound()),
        SourceProtocol::LightningCsv => Err(NormalizeError::UnsupportedRecord {
            protocol,
            dataset,
            detail: "mapped Lightning CSV records require a mapping",
        }),
        SourceProtocol::Phoenixd => Err(NormalizeError::UnsupportedRecord {
            protocol,
            dataset,
            detail: "Phoenixd native payments are review-only",
        }),
        SourceProtocol::Cln => decode_cln_object(dataset, object, bytes, limits),
        SourceProtocol::Lnd => decode_lnd_object(dataset, object, bytes, limits),
    }
}

#[doc = r" Decodes one Core Lightning record for its dataset."]
fn decode_cln_object(
    dataset: DatasetKind,
    object: &Map<String, Value>,
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    let protocol = SourceProtocol::Cln;
    match dataset {
        DatasetKind::Forwards => decode_cln_forward(object),
        DatasetKind::Payments => decode_cln_payment(object),
        DatasetKind::Invoices => decode_cln_invoice(object),
        DatasetKind::Channels => decode_channel(object, protocol),
        DatasetKind::Transactions => decode_transaction(object, protocol),
        DatasetKind::OpenChannels | DatasetKind::ClosedChannels => {
            Err(NormalizeError::UnsupportedRecord {
                protocol,
                dataset,
                detail: "native channel snapshots are LND only",
            })
        }
        DatasetKind::ChannelMovements => {
            decode_cln_movement(crate::movements::MovementKind::Channel, bytes, limits)
        }
        DatasetKind::ChainMovements => {
            decode_cln_movement(crate::movements::MovementKind::Chain, bytes, limits)
        }
    }
}

#[doc = r" Decodes one LND record for its dataset."]
fn decode_lnd_object(
    dataset: DatasetKind,
    object: &Map<String, Value>,
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    let protocol = SourceProtocol::Lnd;
    match dataset {
        DatasetKind::Forwards => decode_lnd_forward(object),
        DatasetKind::Payments => decode_lnd_payment(object, limits),
        DatasetKind::Invoices => decode_lnd_invoice(object, limits),
        DatasetKind::Channels => decode_channel(object, protocol),
        DatasetKind::Transactions => {
            super::transaction::decode_lnd_transaction(object, bytes, limits)
        }
        DatasetKind::OpenChannels | DatasetKind::ClosedChannels => {
            Err(NormalizeError::UnsupportedRecord {
                protocol,
                dataset,
                detail: "native channel snapshots require an explicit lifecycle adapter",
            })
        }
        DatasetKind::ChannelMovements | DatasetKind::ChainMovements => {
            Err(NormalizeError::UnsupportedRecord {
                protocol,
                dataset,
                detail: "native movement datasets are Core Lightning only",
            })
        }
    }
}

fn decode_cln_movement(
    kind: crate::movements::MovementKind,
    bytes: &[u8],
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    let dataset = match kind {
        crate::movements::MovementKind::Channel => DatasetKind::ChannelMovements,
        crate::movements::MovementKind::Chain => DatasetKind::ChainMovements,
    };
    let payload = OriginalPayload::new(bytes.to_vec(), RecordEncoding::Json);
    let max_payload_bytes = usize::try_from(limits.max_payload_bytes).unwrap_or(usize::MAX);
    let fact = crate::movements::decode_cln_movement_record(&payload, kind, max_payload_bytes)
        .map_err(|error| NormalizeError::InvalidRecord {
            protocol: SourceProtocol::Cln,
            dataset,
            detail: error.to_string(),
            cause: Cause::Rejected,
        })?;
    let prefix = match kind {
        crate::movements::MovementKind::Channel => "cln-channel-movement-index",
        crate::movements::MovementKind::Chain => "cln-chain-movement-index",
    };
    let index = fact.created_index();
    Ok(DecodedRecord {
        source_id: SourceRecordId::new(&format!("{prefix}:{index}"))?,
        source_order: Some(SourceOrdering::Monotonic(index)),
        source_event_time: None,
        fact: super::DecodedFact::NativeMovement(fact),
    })
}

#[doc = r" Decodes retained bytes under one explicit offline decoder contract."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] when the decoder version is unsupported, the"]
#[doc = r" bound is exceeded, or the record violates the selected protocol dataset"]
#[doc = r" schema."]
pub fn decode_record_versioned(
    protocol: SourceProtocol,
    dataset: DatasetKind,
    bytes: &[u8],
    decoder_version: u32,
    limits: SourceLimits,
) -> Result<DecodedRecord, NormalizeError> {
    validate_decoder_version(decoder_version)?;
    decode_record(protocol, dataset, bytes, limits)
}

pub(super) const fn validate_decoder_version(version: u32) -> Result<(), NormalizeError> {
    if version != crate::CURRENT_DECODER_VERSION {
        return Err(NormalizeError::UnsupportedDecoderVersion { version });
    }
    Ok(())
}

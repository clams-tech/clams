#![doc = r" Wire-safe stable identity for LND gRPC `Transaction` and channel rows."]

use super::super::lnd_channel_identity::{LndChannelIdentityError, normalization_error};
use super::super::{DatasetKind, NormalizeError, SourceRecordId, invalid, invalid_caused};
use super::{CLOSED_CHANNELS, OPEN_CHANNELS, PROTOCOL, TRANSACTIONS};
use crate::RecordEncoding;
use crate::lnd_grpc::{
    CHANNEL_SCALARS, CLOSE_SUMMARY_SCALARS, ScanError, TRANSACTION_SCALARS, scan,
};
use crate::{Cause, OriginalPayload};
use bitcoin::{OutPoint, Txid};

#[doc = r" `lnrpc.Transaction.tx_hash` field number."]
const TX_HASH_FIELD: u32 = 1;
#[doc = r" `lnrpc.Channel.channel_point` field number."]
const OPEN_CHANNEL_POINT_FIELD: u32 = 3;
#[doc = r" `lnrpc.ChannelCloseSummary.channel_point` field number."]
const CLOSED_CHANNEL_POINT_FIELD: u32 = 1;

#[doc = r" Strictly scans one LND `Transaction` row and recovers its stable identity."]
#[doc = r""]
#[doc = r" The claimed `tx_hash` must be canonical 32-byte hex and is the identity as"]
#[doc = r" delivered; the raw bytes are never re-hashed against it."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] when the wire is malformed, a non-repeated"]
#[doc = r" field repeats, or the claimed txid cannot be established at all."]
pub(in crate::normalize) fn transaction_row_identity(
    bytes: &[u8],
) -> Result<SourceRecordId, NormalizeError> {
    let dataset = TRANSACTIONS;
    let mut tx_hash: Option<&[u8]> = None;
    scan::<_, ScanError>(bytes, TRANSACTION_SCALARS, |number, value| {
        if number == TX_HASH_FIELD {
            tx_hash = value.as_bytes();
        }
        Ok(())
    })
    .map_err(|error| wire_error(dataset, error))?;
    let claimed = tx_hash.ok_or_else(|| invalid(PROTOCOL, dataset, "missing tx_hash"))?;
    let claimed = std::str::from_utf8(claimed).map_err(|error| {
        invalid_caused(
            PROTOCOL,
            dataset,
            "tx_hash must be a string",
            Cause::from(error),
        )
    })?;
    let txid = parse_txid(claimed)?;
    Ok(SourceRecordId::new(&format!("lnd-transaction:{txid}"))?)
}

#[doc = r" Strictly scans one LND `Channel` or `ChannelCloseSummary` row and"]
#[doc = r" recovers its canonical non-null funding outpoint identity."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] when the wire is malformed, a non-repeated"]
#[doc = r" field repeats, or the row has no canonical non-null `channel_point`."]
pub(in crate::normalize) fn channel_row_identity(
    bytes: &[u8],
    dataset: DatasetKind,
) -> Result<SourceRecordId, NormalizeError> {
    let (outpoint, prefix) = channel_row_funding_identity(bytes, dataset)
        .map_err(|error| normalization_error(PROTOCOL, dataset, error))?;
    Ok(SourceRecordId::new(&format!("{prefix}:{outpoint}"))?)
}

#[doc = r" Decodes and validates the exact funding outpoint from one retained gRPC"]
#[doc = r" channel row."]
#[doc = r""]
#[doc = r" The payload must be valid retained protobuf bytes and the dataset must be"]
#[doc = r" either the open- or closed-channel snapshot. The byte limit is checked"]
#[doc = r" before protobuf scanning. This returns source identity evidence only; it"]
#[doc = r" does not establish wallet ownership, balance, or channel status."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects an invalid payload digest/length, non-protobuf encoding, unsupported"]
#[doc = r" dataset, an over-limit row, malformed protobuf, or a missing, null, or"]
#[doc = r" noncanonical channel point. Errors use the same type as REST channel"]
#[doc = r" identity so callers can handle both transports through one boundary."]
pub fn decode_lnd_grpc_channel_funding_outpoint(
    payload: &OriginalPayload,
    dataset: DatasetKind,
    max_payload_bytes: u64,
) -> Result<OutPoint, LndChannelIdentityError> {
    if !matches!(dataset, OPEN_CHANNELS | CLOSED_CHANNELS) {
        return Err(LndChannelIdentityError::UnsupportedDataset);
    }
    if payload.encoding != RecordEncoding::Protobuf {
        return Err(LndChannelIdentityError::InvalidPayload(Cause::Rejected));
    }
    let payload_length = u64::try_from(payload.bytes.len())
        .map_err(|error| LndChannelIdentityError::PayloadTooLarge(Cause::from(error)))?;
    if payload_length > max_payload_bytes {
        return Err(LndChannelIdentityError::PayloadTooLarge(Cause::Rejected));
    }
    channel_row_funding_identity(&payload.bytes, dataset).map(|(outpoint, _)| outpoint)
}

fn channel_row_funding_identity(
    bytes: &[u8],
    dataset: DatasetKind,
) -> Result<(OutPoint, &'static str), LndChannelIdentityError> {
    let (scalars, field, prefix) = match dataset {
        OPEN_CHANNELS => (
            CHANNEL_SCALARS,
            OPEN_CHANNEL_POINT_FIELD,
            "lnd-open-channel",
        ),
        CLOSED_CHANNELS => (
            CLOSE_SUMMARY_SCALARS,
            CLOSED_CHANNEL_POINT_FIELD,
            "lnd-closed-channel",
        ),
        DatasetKind::Forwards
        | DatasetKind::Payments
        | DatasetKind::Invoices
        | DatasetKind::Channels
        | DatasetKind::Transactions
        | DatasetKind::ChannelMovements
        | DatasetKind::ChainMovements => {
            return Err(LndChannelIdentityError::UnsupportedDataset);
        }
    };
    let mut point: Option<&[u8]> = None;
    scan::<_, ScanError>(bytes, scalars, |number, value| {
        if number == field {
            point = value.as_bytes();
        }
        Ok(())
    })
    .map_err(|error| LndChannelIdentityError::InvalidProtobuf(Cause::from(error)))?;
    let point = point.ok_or(LndChannelIdentityError::InvalidOutpoint(Cause::Rejected))?;
    let text = std::str::from_utf8(point)
        .map_err(|error| LndChannelIdentityError::InvalidOutpoint(Cause::from(error)))?;
    let outpoint = text
        .parse::<OutPoint>()
        .map_err(|error| LndChannelIdentityError::InvalidOutpoint(Cause::from(error)))?;
    if text != outpoint.to_string() || outpoint.is_null() {
        return Err(LndChannelIdentityError::InvalidOutpoint(Cause::Rejected));
    }
    Ok((outpoint, prefix))
}

#[doc = r" Requires the claimed txid text to be canonical lowercase 32-byte hex."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`NormalizeError`] when the text is not canonical hex."]
fn parse_txid(claimed: &str) -> Result<Txid, NormalizeError> {
    let dataset = TRANSACTIONS;
    let txid = claimed.parse::<Txid>().map_err(|error| {
        invalid_caused(
            PROTOCOL,
            dataset,
            "tx_hash must be 32-byte hex",
            Cause::from(error),
        )
    })?;
    if claimed != txid.to_string() {
        return Err(invalid(
            PROTOCOL,
            dataset,
            "tx_hash must be canonical lowercase hex",
        ));
    }
    Ok(txid)
}

#[doc = r" Maps closed scan failures to redacted wire errors for one dataset."]
fn wire_error(dataset: DatasetKind, error: ScanError) -> NormalizeError {
    match error {
        ScanError::InvalidWire(cause) => {
            invalid_caused(PROTOCOL, dataset, "invalid LND protobuf wire", cause)
        }
        ScanError::DuplicateField => invalid(PROTOCOL, dataset, "duplicate non-repeated LND field"),
    }
}

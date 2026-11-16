#![doc = "LND channel identity."]
use super::{DatasetKind, Map, SourceProtocol, SourceRecordId, Value};
use crate::Cause;
use crate::{OriginalPayload, RecordEncoding};
use bitcoin::OutPoint;

#[doc = r" Request-selected stable identity for one native LND channel row."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LndChannelIdentity {
    funding_outpoint: OutPoint,
    short_channel_id: Option<u64>,
    source_id: SourceRecordId,
}

impl LndChannelIdentity {
    #[doc = r" Exact funding outpoint parsed from `channel_point`."]
    #[must_use]
    pub const fn funding_outpoint(&self) -> OutPoint {
        self.funding_outpoint
    }
    #[doc = r" The nonzero `chan_id` (short channel ID) the row reports, if any."]
    #[must_use]
    pub const fn short_channel_id(&self) -> Option<u64> {
        self.short_channel_id
    }
    #[doc = r" Dataset-qualified stable source record identity."]
    #[must_use]
    pub const fn source_id(&self) -> &SourceRecordId {
        &self.source_id
    }
}

#[doc = r" Safe structural channel identity failures."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LndChannelIdentityError {
    #[doc = r" Only the two native LND channel datasets are accepted."]
    #[error("unsupported LND channel dataset")]
    UnsupportedDataset,
    #[doc = r" Retention metadata is invalid or the payload uses another encoding."]
    #[error("invalid retained LND channel payload: {0}")]
    InvalidPayload(Cause),
    #[doc = r" The retained payload exceeds the caller's configured byte limit."]
    #[error("retained LND channel payload exceeds its byte limit: {0}")]
    PayloadTooLarge(Cause),
    #[doc = r" The retained protobuf row is malformed or has duplicate scalar fields."]
    #[error("invalid retained LND channel protobuf: {0}")]
    InvalidProtobuf(Cause),
    #[doc = r" `channel_point` is absent or not a canonical outpoint."]
    #[error("invalid LND channel funding outpoint: {0}")]
    InvalidOutpoint(Cause),
}

#[doc = r" Proves the request-selected open or closed identity from `channel_point` only."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects another dataset, invalid retained JSON, or a noncanonical outpoint."]
pub fn identify_lnd_channel(
    payload: &OriginalPayload,
    dataset: DatasetKind,
) -> Result<LndChannelIdentity, LndChannelIdentityError> {
    let prefix = match dataset {
        DatasetKind::OpenChannels => "lnd-open-channel",
        DatasetKind::ClosedChannels => "lnd-closed-channel",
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
    if payload.encoding != RecordEncoding::Json {
        return Err(LndChannelIdentityError::InvalidPayload(Cause::Rejected));
    }
    let object = crate::native_json::object(&payload.bytes)
        .map_err(LndChannelIdentityError::InvalidPayload)?;
    identity_from_object(&object, prefix)
}

pub(super) fn identity_from_object(
    object: &Map<String, Value>,
    prefix: &str,
) -> Result<LndChannelIdentity, LndChannelIdentityError> {
    let text = object
        .get("channel_point")
        .and_then(Value::as_str)
        .ok_or(LndChannelIdentityError::InvalidOutpoint(Cause::Rejected))?;
    let outpoint = text
        .parse::<OutPoint>()
        .map_err(|error| LndChannelIdentityError::InvalidOutpoint(Cause::from(error)))?;
    if text != outpoint.to_string() || outpoint.is_null() {
        return Err(LndChannelIdentityError::InvalidOutpoint(Cause::Rejected));
    }
    let source_id = SourceRecordId::new(&format!("{prefix}:{outpoint}"))
        .map_err(|error| LndChannelIdentityError::InvalidOutpoint(Cause::from(error)))?;
    let short_channel_id = match object.get("chan_id").and_then(Value::as_str) {
        None => None,
        Some(text) => Some(
            text.parse::<u64>()
                .map_err(|error| LndChannelIdentityError::InvalidPayload(Cause::from(error)))?,
        )
        .filter(|id| *id > 0),
    };
    Ok(LndChannelIdentity {
        funding_outpoint: outpoint,
        short_channel_id,
        source_id,
    })
}

pub(super) fn normalization_error(
    protocol: SourceProtocol,
    dataset: DatasetKind,
    error: LndChannelIdentityError,
) -> super::NormalizeError {
    super::NormalizeError::InvalidRecord {
        protocol,
        dataset,
        detail: error.to_string(),
        cause: Cause::Rejected,
    }
}

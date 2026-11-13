#![doc = "Decoding of LND closed-channel funding records."]
use super::{
    FundingDecodeError as Error, FundingOpener, NativeFundingPush, NativeFundingRecord, metadata,
};
use crate::closing::{ClosingDecodeError, ClosingInitiator};
use crate::{Cause, OriginalPayload, RecordEncoding, SourceProtocol};

#[doc = r" Decodes one LND `ClosedChannels.channels[]` JSON object into funding facts."]
#[doc = r""]
#[doc = r" The funding anchor, capacity, and `open_initiator` come from the closed row."]
#[doc = r" `INITIATOR_LOCAL` and `INITIATOR_REMOTE` set the opener; `INITIATOR_BOTH`,"]
#[doc = r" `INITIATOR_UNKNOWN`, and an absent field leave it unknown. A closed row has no"]
#[doc = r" push amount or commitment type, so the push stays absent and channel type is"]
#[doc = r" not checked. Contributions remain absent. Custom channels are unsupported."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed error for unsupported, malformed, or oversized payloads and"]
#[doc = r" missing funding outpoints. `max_bytes` bounds parsing work."]
pub fn decode_lnd_closed_funding_record(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeFundingRecord, Error> {
    metadata(payload, max_bytes, RecordEncoding::Json)?;
    let fields = crate::native_json::object(&payload.bytes).map_err(Error::InvalidJson)?;
    let custom = fields
        .get("custom_channel_data")
        .map(|value| {
            value
                .as_str()
                .ok_or(Error::InvalidField("custom_channel_data", Cause::Rejected))
        })
        .transpose()?;
    if custom.is_some_and(|data| !data.is_empty()) {
        return Err(Error::Unsupported("custom channel"));
    }
    let closing = crate::closing::lnd_closing_fields(&fields)?;
    Ok(NativeFundingRecord {
        protocol: SourceProtocol::Lnd,
        outpoint: closing.outpoint(),
        capacity_sat: closing.capacity_sat(),
        local_contribution_sat: None,
        remote_contribution_sat: None,
        push: closed_push(&fields)?,
        opener: closing.opener().and_then(opener),
    })
}

#[doc = r" The opening push an archive copied onto the row from the channel's open record, if any."]
fn closed_push(
    fields: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<NativeFundingPush>, Error> {
    let Some(value) = fields.get("push_amount_sat") else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or(Error::InvalidField("push_amount_sat", Cause::Rejected))?;
    text.parse::<u64>()
        .map(|sat| Some(NativeFundingPush::TruncatedSat(sat)))
        .map_err(|error| Error::InvalidField("push_amount_sat", Cause::from(error)))
}

#[doc = r" Maps a closed-row opening initiator to a single opener, when there is one."]
pub(super) const fn opener(initiator: ClosingInitiator) -> Option<FundingOpener> {
    match initiator {
        ClosingInitiator::Local => Some(FundingOpener::Local),
        ClosingInitiator::Remote => Some(FundingOpener::Remote),
        ClosingInitiator::Both | ClosingInitiator::Unknown => None,
    }
}

impl From<ClosingDecodeError> for Error {
    fn from(error: ClosingDecodeError) -> Self {
        match error {
            ClosingDecodeError::PayloadTooLarge => Self::PayloadTooLarge,
            ClosingDecodeError::UnsupportedEncoding => Self::UnsupportedEncoding,
            ClosingDecodeError::InvalidJson(cause) => Self::InvalidJson(cause),
            ClosingDecodeError::InvalidProtobuf(cause) => Self::InvalidProtobuf(cause),
            ClosingDecodeError::MissingField(field) => Self::MissingField(field),
            ClosingDecodeError::InvalidField(field, cause) => Self::InvalidField(field, cause),
        }
    }
}

#![doc = "LND channel snapshot records."]
use super::{ChannelSnapshotRequest, DecodeError, LndChannelIdentityError, identify_lnd_channel};
use crate::Cause;
use crate::raw_records::{from_exact, records_object};
use crate::{DatasetKind, OriginalPayload, RecordEncoding, SourceRecordId};
use bitcoin::OutPoint;
use std::{collections::BTreeSet, fmt};

#[doc = r" One exact row from a request-selected channel snapshot."]
#[derive(Clone, PartialEq, Eq)]
pub struct ChannelSnapshotRecord<'a> {
    original: &'a [u8],
    funding_outpoint: OutPoint,
    short_channel_id: Option<u64>,
    source_id: SourceRecordId,
}

impl<'a> ChannelSnapshotRecord<'a> {
    #[doc = r" Borrows the exact object bytes, preserving whitespace and field presence."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }
    #[doc = r" The open-channel object without `lifetime` and `uptime`, which are monitoring clock"]
    #[doc = r" counters that grow every second and are not facts about the channel."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`DecodeError::InvalidJson`] when the object cannot be re-read as JSON."]
    pub fn canonical_open(&self) -> Result<Vec<u8>, DecodeError> {
        let mut object: serde_json::Map<String, serde_json::Value> =
            serde_json::from_slice(self.original)
                .map_err(|error| DecodeError::InvalidJson(Cause::from(error)))?;
        object.remove("lifetime");
        object.remove("uptime");
        serde_json::to_vec(&object).map_err(|error| DecodeError::InvalidJson(Cause::from(error)))
    }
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
    #[doc = r" Request-selected open or closed source identity."]
    #[must_use]
    pub const fn source_id(&self) -> &SourceRecordId {
        &self.source_id
    }
}

#[doc = r" Current open-channel rows from one bounded response."]
#[derive(Clone, PartialEq, Eq)]
pub struct OpenChannelSnapshot<'a> {
    records: Vec<ChannelSnapshotRecord<'a>>,
}
impl<'a> OpenChannelSnapshot<'a> {
    #[doc = r" Exact current open-channel rows in response order."]
    #[must_use]
    pub fn records(&self) -> &[ChannelSnapshotRecord<'a>] {
        &self.records
    }
}

#[doc = r" Current closed-channel rows from one bounded response."]
#[derive(Clone, PartialEq, Eq)]
pub struct ClosedChannelSnapshot<'a> {
    records: Vec<ChannelSnapshotRecord<'a>>,
}
impl<'a> ClosedChannelSnapshot<'a> {
    #[doc = r" Exact current closed-channel rows in response order."]
    #[must_use]
    pub fn records(&self) -> &[ChannelSnapshotRecord<'a>] {
        &self.records
    }
}

pub(super) fn decode_open(
    bytes: &[u8],
    request: ChannelSnapshotRequest,
) -> Result<OpenChannelSnapshot<'_>, DecodeError> {
    decode(bytes, request, DatasetKind::OpenChannels, "channels")
        .map(|records| OpenChannelSnapshot { records })
}

pub(super) fn decode_closed(
    bytes: &[u8],
    request: ChannelSnapshotRequest,
) -> Result<ClosedChannelSnapshot<'_>, DecodeError> {
    decode(bytes, request, DatasetKind::ClosedChannels, "channels")
        .map(|records| ClosedChannelSnapshot { records })
}

fn decode<'a>(
    bytes: &'a [u8],
    request: ChannelSnapshotRequest,
    dataset: DatasetKind,
    field: &'static str,
) -> Result<Vec<ChannelSnapshotRecord<'a>>, DecodeError> {
    let raw = from_exact(
        bytes,
        records_object(
            field,
            usize::from(request.max_records()),
            "an LND channel snapshot",
        ),
    )
    .map_err(DecodeError::InvalidJson)?;
    if raw.too_large {
        return Err(DecodeError::PageTooLarge(Cause::Rejected));
    }
    decode_records(raw.records, dataset)
}

pub(super) fn decode_records(
    raw: Vec<&serde_json::value::RawValue>,
    dataset: DatasetKind,
) -> Result<Vec<ChannelSnapshotRecord<'_>>, DecodeError> {
    let mut seen = BTreeSet::new();
    raw.into_iter()
        .map(|raw| {
            let original = raw.get().as_bytes();
            let payload = OriginalPayload::new(original.to_vec(), RecordEncoding::Json);
            let identity =
                identify_lnd_channel(&payload, dataset).map_err(|error| match error {
                    LndChannelIdentityError::InvalidPayload(cause) => {
                        DecodeError::InvalidJson(cause)
                    }
                    LndChannelIdentityError::PayloadTooLarge(cause)
                    | LndChannelIdentityError::InvalidProtobuf(cause)
                    | LndChannelIdentityError::InvalidOutpoint(cause) => {
                        DecodeError::InvalidField(cause)
                    }
                    LndChannelIdentityError::UnsupportedDataset => {
                        DecodeError::InvalidField(Cause::Rejected)
                    }
                })?;
            if !seen.insert(identity.funding_outpoint()) {
                return Err(DecodeError::InvalidOrder(Cause::Rejected));
            }
            Ok(ChannelSnapshotRecord {
                original,
                funding_outpoint: identity.funding_outpoint(),
                short_channel_id: identity.short_channel_id(),
                source_id: identity.source_id().clone(),
            })
        })
        .collect()
}

impl fmt::Debug for ChannelSnapshotRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChannelSnapshotRecord([redacted])")
    }
}
impl fmt::Debug for OpenChannelSnapshot<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OpenChannelSnapshot([redacted])")
    }
}
impl fmt::Debug for ClosedChannelSnapshot<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ClosedChannelSnapshot([redacted])")
    }
}

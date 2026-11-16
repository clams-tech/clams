#![doc = r" Bounded snapshot decoding for `ListChannelsResponse` and"]
#![doc = r" `ClosedChannelsResponse`."]
#![doc = r""]
#![doc = r" The request row cap bounds the retained row vector before any row is"]
#![doc = r" decoded. Each exact nested row is validated for modeled-wire validity by"]
#![doc = r" the generated lnrpc decoder and must carry a canonical non-null funding"]
#![doc = r" `channel_point`; funding outpoints are distinct within one snapshot."]
#![doc = r" Identity is the request-selected dataset prefix plus the funding outpoint,"]
#![doc = r" matching the REST profile exactly; no custody, ownership, or lifecycle is"]
#![doc = r" inferred from the row."]

use super::model::{ChannelRecord, ClosedChannelSnapshot, DecodeError, OpenChannelSnapshot};
use super::scan::{ScanError, scan};
use crate::Cause;
use crate::SourceRecordId;
use crate::lnd_rest::ChannelSnapshotRequest;
use bitcoin::OutPoint;
use lnd_rs::proto::lnrpc::{Channel, ChannelCloseSummary};
use prost::Message;
use std::collections::BTreeSet;

#[doc = r" `ListChannelsResponse.channels` field number."]
const OPEN_RECORD_FIELD: u32 = 11;
#[doc = r" `ClosedChannelsResponse.channels` field number."]
const CLOSED_RECORD_FIELD: u32 = 1;
#[doc = r" `lnrpc.Channel` non-repeated fields (15 and 31 are repeated)."]
pub(crate) const CHANNEL_SCALARS: &[u32] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
    28, 29, 30, 32, 33, 34, 35, 36, 37,
];
#[doc = r" `lnrpc.ChannelCloseSummary` non-repeated fields (13 and 14 are repeated)."]
pub(crate) const CLOSE_SUMMARY_SCALARS: &[u32] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 15, 16];

#[doc = r" Decodes one `ListChannelsResponse` and its exact nested `Channel` rows."]
pub(super) fn open_channels(
    bytes: &[u8],
    request: ChannelSnapshotRequest,
) -> Result<OpenChannelSnapshot<'_>, DecodeError> {
    snapshot(
        bytes,
        request,
        OPEN_RECORD_FIELD,
        "lnd-open-channel",
        decode_open_row,
    )
    .map(|rows| OpenChannelSnapshot { rows })
}

#[doc = r" Decodes one `ClosedChannelsResponse` and its exact nested"]
#[doc = r" `ChannelCloseSummary` rows."]
pub(super) fn closed_channels(
    bytes: &[u8],
    request: ChannelSnapshotRequest,
) -> Result<ClosedChannelSnapshot<'_>, DecodeError> {
    snapshot(
        bytes,
        request,
        CLOSED_RECORD_FIELD,
        "lnd-closed-channel",
        decode_closed_row,
    )
    .map(|rows| ClosedChannelSnapshot { rows })
}

#[doc = r" Walks one channel snapshot envelope with the shared wire scanner: the row"]
#[doc = r" cap is enforced before rows are decoded, unknown envelope fields are"]
#[doc = r" consumed, and each row yields a"]
#[doc = r" request-scoped record with distinct funding outpoints."]
fn snapshot<'a>(
    bytes: &'a [u8],
    request: ChannelSnapshotRequest,
    record_field: u32,
    prefix: &'static str,
    decode_row: impl Fn(&[u8]) -> Result<(OutPoint, Option<u64>), DecodeError>,
) -> Result<Vec<ChannelRecord<'a>>, DecodeError> {
    let limit = usize::from(request.max_records());
    let mut rows: Vec<&'a [u8]> = Vec::with_capacity(limit.min(1000));
    scan::<_, DecodeError>(bytes, &[], |number, value| {
        if number == record_field {
            let row = value
                .as_bytes()
                .ok_or(ScanError::InvalidWire(Cause::Rejected))?;
            if rows.len() >= limit {
                return Err(DecodeError::PageTooLarge);
            }
            rows.push(row);
        }
        Ok(())
    })?;
    let mut seen = BTreeSet::new();
    let mut records = Vec::with_capacity(rows.len());
    for row in rows {
        let (funding_outpoint, short_channel_id) = decode_row(row)?;
        if !seen.insert(funding_outpoint) {
            return Err(DecodeError::InvalidField(Cause::Rejected));
        }
        let source_id = SourceRecordId::new(&format!("{prefix}:{funding_outpoint}"))
            .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
        records.push(ChannelRecord {
            original: row,
            funding_outpoint,
            short_channel_id,
            source_id,
        });
    }
    Ok(records)
}

#[doc = r" Decodes one exact nested `Channel` row for modeled-wire validity and"]
#[doc = r" extracts its canonical non-null funding outpoint and nonzero `chan_id`."]
fn decode_open_row(row: &[u8]) -> Result<(OutPoint, Option<u64>), DecodeError> {
    scan::<_, ScanError>(row, CHANNEL_SCALARS, |_, _| Ok(())).map_err(DecodeError::from)?;
    let message =
        Channel::decode(row).map_err(|error| DecodeError::InvalidWire(Cause::from(error)))?;
    Ok((
        funding_outpoint(&message.channel_point)?,
        (message.chan_id > 0).then_some(message.chan_id),
    ))
}

#[doc = r" Decodes one exact nested `ChannelCloseSummary` row for modeled-wire"]
#[doc = r" validity and extracts its canonical non-null funding outpoint and nonzero `chan_id`."]
fn decode_closed_row(row: &[u8]) -> Result<(OutPoint, Option<u64>), DecodeError> {
    scan::<_, ScanError>(row, CLOSE_SUMMARY_SCALARS, |_, _| Ok(())).map_err(DecodeError::from)?;
    let message = ChannelCloseSummary::decode(row)
        .map_err(|error| DecodeError::InvalidWire(Cause::from(error)))?;
    Ok((
        funding_outpoint(&message.channel_point)?,
        (message.chan_id > 0).then_some(message.chan_id),
    ))
}

#[doc = r" Requires the canonical, non-null funding outpoint shared by both datasets."]
fn funding_outpoint(text: &str) -> Result<OutPoint, DecodeError> {
    let outpoint = text
        .parse::<OutPoint>()
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    if text != outpoint.to_string() || outpoint.is_null() {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    Ok(outpoint)
}

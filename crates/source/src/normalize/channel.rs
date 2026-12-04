#![doc = "Normalization of channel funding and channel record identity."]
use super::{
    Amount, ChannelFact, DatasetKind, DecodedFact, DecodedRecord, ExactAmount, Map, NormalizeError,
    SourceProtocol, SourceRecordId, Value, hex, invalid, invalid_caused, optional_hash_field,
    optional_text, optional_u32, optional_u64,
};
use crate::Cause;

pub(crate) fn required_channel_funding(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
) -> Result<([u8; 32], u32), NormalizeError> {
    let dataset = DatasetKind::Channels;
    let channel_point = optional_text(object, "channel_point");
    if object.contains_key("channel_point") && channel_point.is_none() {
        return Err(invalid(protocol, dataset, "channel_point must be text"));
    }
    let channel_outpoint = channel_point
        .as_deref()
        .map(|point| {
            point
                .rsplit_once(':')
                .and_then(|(txid, index)| {
                    Some((
                        crate::bytes32::decode_hex(txid)?,
                        crate::native_json::parse_ascii_u32(index)?,
                    ))
                })
                .ok_or_else(|| invalid(protocol, dataset, "invalid channel_point"))
        })
        .transpose()?;
    let funding_txid = optional_hash_field(object, "funding_txid", protocol, dataset)?
        .or_else(|| channel_outpoint.map(|(txid, _)| txid));
    let funding_output_index = optional_u64(object, "funding_outnum", protocol, dataset)?
        .or(optional_u64(object, "output_index", protocol, dataset)?)
        .map(|value| {
            u32::try_from(value).map_err(|error| {
                invalid_caused(
                    protocol,
                    dataset,
                    "funding output index exceeds u32",
                    Cause::from(error),
                )
            })
        })
        .transpose()?
        .or_else(|| channel_outpoint.map(|(_, index)| index));
    if let Some((txid, index)) = channel_outpoint
        && (funding_txid != Some(txid) || funding_output_index != Some(index))
    {
        return Err(invalid(
            protocol,
            dataset,
            "contradictory channel funding identity",
        ));
    }
    let output_alias = optional_u32(object, "output_index", protocol, dataset)?;
    if output_alias.is_some() && output_alias != funding_output_index {
        return Err(invalid(
            protocol,
            dataset,
            "contradictory funding output indexes",
        ));
    }
    match (funding_txid, funding_output_index) {
        (Some(txid), Some(index)) => Ok((txid, index)),
        _ => Err(invalid(
            protocol,
            dataset,
            "missing channel funding outpoint",
        )),
    }
}

pub(crate) fn channel_record_id(
    protocol: SourceProtocol,
    funding_txid: [u8; 32],
    funding_output_index: u32,
) -> Result<SourceRecordId, NormalizeError> {
    Ok(SourceRecordId::new(&format!(
        "{}-channel:{}:{funding_output_index}",
        protocol.as_str(),
        hex(&funding_txid)
    ))?)
}

pub(super) fn decode_channel(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
) -> Result<DecodedRecord, NormalizeError> {
    let dataset = DatasetKind::Channels;
    let (funding_txid, funding_output_index) = required_channel_funding(object, protocol)?;
    let channel_id = optional_text(object, "channel_id")
        .or_else(|| optional_text(object, "chan_id"))
        .or_else(|| optional_text(object, "channel_point"))
        .or_else(|| optional_text(object, "short_channel_id"))
        .unwrap_or_else(|| format!("{}:{funding_output_index}", hex(&funding_txid)));
    let capacity_sats = optional_u64(object, "capacity", protocol, dataset)?;
    Ok(DecodedRecord {
        source_id: channel_record_id(protocol, funding_txid, funding_output_index)?,
        source_order: None,
        source_event_time: None,
        fact: DecodedFact::Channel(ChannelFact {
            channel_id,
            funding_txid: Some(funding_txid),
            funding_output_index: Some(funding_output_index),
            remote_node: optional_text(object, "remote_pubkey")
                .or_else(|| optional_text(object, "peer_id")),
            capacity: capacity_sats.map(|value| ExactAmount::new(Amount::from_sats(value))),
            active: object.get("active").and_then(Value::as_bool),
            opened_height: None,
            closed_height: None,
            closing_txid: None,
        }),
    })
}

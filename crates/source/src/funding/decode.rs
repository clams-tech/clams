#![doc = "Decoding of native channel funding records."]
use crate::Cause;
use crate::native_json::NativeAmountText;
use bitcoin::{OutPoint, Txid};
use serde::Deserialize;
use serde_json::Value;

fn decode_unique_json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    let object = crate::native_json::object(bytes).map_err(Error::InvalidJson)?;
    serde_json::from_value(Value::Object(object))
        .map_err(|error| Error::InvalidJson(Cause::from(error)))
}

use super::{
    FundingDecodeError as Error, FundingOpener, NativeFundingPush, NativeFundingRecord, metadata,
};
use crate::{OriginalPayload, SourceProtocol};

#[derive(Deserialize)]
struct ClnRecord {
    funding_txid: Option<String>,
    funding_outnum: Option<u32>,
    total_msat: Option<Value>,
    funding: Option<ClnFunding>,
    funding_pushed_msat: Option<Value>,
    opener: Option<String>,
    inflight: Option<Vec<Value>>,
    state: Option<String>,
    features: Option<Vec<String>>,
    channel_type: Option<ClnChannelType>,
}

#[derive(Deserialize)]
struct ClnChannelType {
    names: Option<Vec<String>>,
    bits: Option<Vec<u32>>,
}

#[derive(Deserialize)]
struct ClnFunding {
    #[serde(rename = "local_funds_msat")]
    local_funds: Option<Value>,
    #[serde(rename = "remote_funds_msat")]
    remote_funds: Option<Value>,
    #[serde(rename = "pushed_msat")]
    pushed: Option<Value>,
    #[serde(rename = "fee_paid_msat")]
    fee_paid: Option<Value>,
    #[serde(rename = "fee_rcvd_msat")]
    fee_rcvd: Option<Value>,
}

#[derive(Deserialize)]
struct LndRecord {
    channel_point: Option<String>,
    capacity: Option<Value>,
    push_amount_sat: Option<Value>,
    initiator: Option<bool>,
    commitment_type: Option<Value>,
    custom_channel_data: Option<String>,
}

#[doc = r" Decodes one CLN `listpeerchannels.channels[]` JSON object."]
#[doc = r""]
#[doc = r" `funding.*` supplies contributions and push; a closed channel's flat"]
#[doc = r" `funding_pushed_msat` supplies its push, and a closed record without it reports"]
#[doc = r" none. `to_us_msat`, current balances,"]
#[doc = r" and legacy top-level `push_msat` are not opening evidence. Inflight or splice"]
#[doc = r" states, nonzero peer opening fees, and unknown channel-type bits are unsupported."]
#[doc = r" Missing optional amounts stay absent. The caller retains the payload and"]
#[doc = r" supplies separate protocol evidence before treating this as an original opening."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed error for unsupported, malformed, inconsistent, or oversized"]
#[doc = r" payloads and missing funding outpoints. `max_bytes` bounds parsing work."]
pub fn decode_cln_funding_record(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeFundingRecord, Error> {
    metadata(payload, max_bytes, crate::RecordEncoding::Json)?;
    let raw_record: ClnRecord = decode_unique_json(&payload.bytes)?;
    check_cln_format(&raw_record)?;
    let txid = raw_record
        .funding_txid
        .ok_or(Error::MissingField("funding_txid"))?
        .parse::<Txid>()
        .map_err(|error| Error::InvalidField("funding_txid", Cause::from(error)))?;
    let vout = raw_record
        .funding_outnum
        .ok_or(Error::MissingField("funding_outnum"))?;
    let opener = match raw_record.opener.as_deref() {
        None => None,
        Some("local") => Some(FundingOpener::Local),
        Some("remote") => Some(FundingOpener::Remote),
        Some(_) => return Err(Error::InvalidField("opener", Cause::Rejected)),
    };
    let capacity_sat = whole_sats(raw_record.total_msat.as_ref(), "total_msat")?;
    let (local_contribution_sat, remote_contribution_sat, push) = match raw_record.funding {
        None => (None, None, None),
        Some(funding) => cln_contributions(&funding)?,
    };
    let push = match push {
        Some(push) => Some(push),
        None => integer(
            raw_record.funding_pushed_msat.as_ref(),
            "funding_pushed_msat",
            NativeAmountText::Msat,
        )?
        .map(NativeFundingPush::ExactMsat),
    };
    if let (Some(local), Some(remote), Some(capacity)) = (
        local_contribution_sat,
        remote_contribution_sat,
        capacity_sat,
    ) && local.checked_add(remote) != Some(capacity)
    {
        return Err(Error::ConflictingAmounts);
    }
    Ok(NativeFundingRecord {
        protocol: SourceProtocol::Cln,
        outpoint: OutPoint { txid, vout },
        capacity_sat,
        local_contribution_sat,
        remote_contribution_sat,
        push,
        opener,
    })
}

#[doc = r" Local and remote opening contributions in satoshis, then the exact push."]
type ClnContributions = (Option<u64>, Option<u64>, Option<NativeFundingPush>);

#[doc = r" Decodes exact opening contributions and push after rejecting peer opening fees."]
fn cln_contributions(funding: &ClnFunding) -> Result<ClnContributions, Error> {
    for (field, value) in [
        ("funding.fee_paid_msat", &funding.fee_paid),
        ("funding.fee_rcvd_msat", &funding.fee_rcvd),
    ] {
        if integer(value.as_ref(), field, NativeAmountText::Msat)?.is_some_and(|amount| amount != 0)
        {
            return Err(Error::Unsupported("peer opening fee"));
        }
    }
    Ok((
        whole_sats(funding.local_funds.as_ref(), "funding.local_funds_msat")?,
        whole_sats(funding.remote_funds.as_ref(), "funding.remote_funds_msat")?,
        integer(
            funding.pushed.as_ref(),
            "funding.pushed_msat",
            NativeAmountText::Msat,
        )?
        .map(NativeFundingPush::ExactMsat),
    ))
}

#[doc = r" Decodes one LND `ListChannels.channels[]` JSON object."]
#[doc = r""]
#[doc = r" Contributions remain absent: `capacity`, `initiator`, and live balances do"]
#[doc = r" not establish them. `push_amount_sat` preserves LND's truncation to satoshis;"]
#[doc = r" it cannot supply an exact millisatoshi push, even when explicitly zero."]
#[doc = r" Taproot, leases, custom channels, and unknown commitment types are unsupported."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed error for unsupported, malformed, inconsistent, or oversized"]
#[doc = r" payloads and missing funding outpoints. `max_bytes` bounds parsing work."]
pub fn decode_lnd_funding_record(
    payload: &OriginalPayload,
    max_bytes: usize,
) -> Result<NativeFundingRecord, Error> {
    metadata(payload, max_bytes, crate::RecordEncoding::Json)?;
    let raw_record: LndRecord = decode_unique_json(&payload.bytes)?;
    if raw_record
        .custom_channel_data
        .as_ref()
        .is_some_and(|data| !data.is_empty())
    {
        return Err(Error::Unsupported("custom channel"));
    }
    if let Some(value) = raw_record.commitment_type {
        let supported = match value {
            Value::String(name) => matches!(
                name.as_str(),
                "UNKNOWN_COMMITMENT_TYPE" | "LEGACY" | "STATIC_REMOTE_KEY" | "ANCHORS"
            ),
            Value::Number(number) => number.as_u64().is_some_and(|number| number <= 3),
            Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => false,
        };
        if !supported {
            return Err(Error::Unsupported("commitment type"));
        }
    }
    let point = raw_record
        .channel_point
        .ok_or(Error::MissingField("channel_point"))?;
    let outpoint = point
        .parse::<OutPoint>()
        .map_err(|error| Error::InvalidField("channel_point", Cause::from(error)))?;
    Ok(NativeFundingRecord {
        protocol: SourceProtocol::Lnd,
        outpoint,
        capacity_sat: integer(
            raw_record.capacity.as_ref(),
            "capacity",
            NativeAmountText::Plain,
        )?,
        local_contribution_sat: None,
        remote_contribution_sat: None,
        push: integer(
            raw_record.push_amount_sat.as_ref(),
            "push_amount_sat",
            NativeAmountText::Plain,
        )?
        .map(NativeFundingPush::TruncatedSat),
        opener: raw_record.initiator.map(|local| {
            if local {
                FundingOpener::Local
            } else {
                FundingOpener::Remote
            }
        }),
    })
}

fn check_cln_format(raw_record: &ClnRecord) -> Result<(), Error> {
    if raw_record
        .inflight
        .as_ref()
        .is_some_and(|values| !values.is_empty())
        || raw_record
            .state
            .as_ref()
            .is_some_and(|state| state.contains("SPLICE"))
    {
        return Err(Error::Unsupported("inflight or spliced channel"));
    }
    let known_name = |name: &str| {
        matches!(
            name,
            "option_static_remotekey"
                | "option_anchor_outputs"
                | "option_anchors"
                | "option_anchors_zero_fee_htlc_tx"
                | "option_zeroconf"
                | "option_scid_alias"
        )
    };
    if raw_record
        .features
        .as_ref()
        .is_some_and(|names| names.iter().any(|name| !known_name(name)))
    {
        return Err(Error::Unsupported("channel feature"));
    }
    if let Some(kind) = &raw_record.channel_type {
        check_cln_channel_type(kind)?;
    }
    Ok(())
}

fn check_cln_channel_type(kind: &ClnChannelType) -> Result<(), Error> {
    let names = if let Some(names) = &kind.names {
        let mut mask = 0_u64;
        for name in names {
            let bit = match name.as_str() {
                "static_remotekey/even" => 12,
                "anchor_outputs/even" => 20,
                "anchors/even" | "anchors_zero_fee_htlc_tx/even" => 22,
                "scid_alias/even" => 46,
                "zeroconf/even" => 50,
                _ => return Err(Error::Unsupported("channel type name")),
            };
            mask = insert_type_bit(mask, bit, "channel_type.names")?;
        }
        Some(mask)
    } else {
        None
    };
    let bits = if let Some(bits) = &kind.bits {
        let mut mask = 0_u64;
        for &bit in bits {
            if !matches!(bit, 12 | 20 | 22 | 46 | 50) {
                return Err(Error::Unsupported("channel type bit"));
            }
            mask = insert_type_bit(mask, bit, "channel_type.bits")?;
        }
        Some(mask)
    } else {
        None
    };
    if let (Some(names), Some(bits)) = (names, bits)
        && names != bits
    {
        return Err(Error::InvalidField(
            "channel_type names/bits mismatch",
            Cause::Rejected,
        ));
    }
    Ok(())
}

const fn insert_type_bit(mask: u64, bit: u32, field: &'static str) -> Result<u64, Error> {
    let flag = 1_u64 << bit;
    if mask & flag != 0 {
        return Err(Error::InvalidField(field, Cause::Rejected));
    }
    Ok(mask | flag)
}

fn whole_sats(value: Option<&Value>, field: &'static str) -> Result<Option<u64>, Error> {
    integer(value, field, NativeAmountText::Msat)?
        .map(|msat| {
            if msat % 1000 != 0 {
                Err(Error::InvalidField(field, Cause::Rejected))
            } else {
                Ok(msat / 1000)
            }
        })
        .transpose()
}

fn integer(
    value: Option<&Value>,
    field: &'static str,
    unit: NativeAmountText,
) -> Result<Option<u64>, Error> {
    value
        .map(|value| match value {
            Value::Number(number) => number
                .as_u64()
                .ok_or(Error::InvalidField(field, Cause::Rejected)),
            Value::String(text) => {
                let digits = match unit {
                    NativeAmountText::Msat => crate::native_json::strip_msat_suffix(text),
                    NativeAmountText::Plain => text,
                };
                crate::native_json::parse_ascii_u64(digits)
                    .ok_or(Error::InvalidField(field, Cause::Rejected))
            }
            Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => {
                Err(Error::InvalidField(field, Cause::Rejected))
            }
        })
        .transpose()
}

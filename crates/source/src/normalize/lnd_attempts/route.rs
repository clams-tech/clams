#![doc = r" LND route amounts, final-hop evidence, and route profile."]

use super::super::{
    Amount, ExactAmount, FinalHopEvidence, Map, NormalizeError, Value, final_hop_evidence,
};
use super::values::{invalid_record, native_msat, native_u64, optional_native_msat};

pub(in crate::normalize) struct DecodedPaymentRoute {
    pub(in crate::normalize) gross: ExactAmount,
    pub(in crate::normalize) fee: ExactAmount,
    pub(in crate::normalize) principal: ExactAmount,
    pub(in crate::normalize) final_evidence: FinalHopEvidence,
    pub(in crate::normalize) unsupported_custom_channel: bool,
    pub(in crate::normalize) first_hop_channel: String,
}

pub(in crate::normalize) fn decode_lnd_payment_route(
    route: &Map<String, Value>,
) -> Result<DecodedPaymentRoute, NormalizeError> {
    let gross = native_msat(route, "total_amt_msat")?;
    let fee = native_msat(route, "total_fees_msat")?;
    let final_hop = final_hop(route)?;
    let final_evidence = final_hop_evidence(final_hop)?;
    let first_hop_amount = optional_native_msat(route, "first_hop_amount_msat")?;
    let custom_channel_data = custom_channel_data_present(route)?;
    route_semantics(
        gross,
        fee,
        final_evidence,
        first_hop_amount,
        custom_channel_data,
        first_hop_channel(route)?,
    )
}

#[doc = r" Pure route amount semantics shared by the REST JSON and gRPC protobuf"]
#[doc = r" decoders. The principal is `gross - fee`, and a divergent first-hop amount"]
#[doc = r" or custom channel data marks a custom-channel route. `first_hop_channel` is the"]
#[doc = r" decimal short channel id the attempt left this node through."]
pub(in crate::normalize) fn route_semantics(
    gross: ExactAmount,
    fee: ExactAmount,
    final_evidence: FinalHopEvidence,
    first_hop_amount: Option<ExactAmount>,
    custom_channel_data: bool,
    first_hop_channel: String,
) -> Result<DecodedPaymentRoute, NormalizeError> {
    let principal = ExactAmount::new(gross.into_amount().checked_sub(fee.into_amount())?);
    let mut unsupported = custom_channel_data;
    if let Some(first_hop) = first_hop_amount {
        let zero = ExactAmount::new(Amount::from_msats(0));
        if first_hop != zero && first_hop != gross {
            unsupported = true;
        }
    }
    Ok(DecodedPaymentRoute {
        gross,
        fee,
        principal,
        final_evidence,
        unsupported_custom_channel: unsupported,
        first_hop_channel,
    })
}

fn custom_channel_data_present(route: &Map<String, Value>) -> Result<bool, NormalizeError> {
    match route.get("custom_channel_data") {
        None | Some(Value::Null) => Ok(false),
        Some(Value::String(value)) if value.is_empty() => Ok(false),
        Some(Value::String(_)) => Ok(true),
        Some(_) => Err(invalid_record("invalid route custom_channel_data")),
    }
}

fn final_hop(route: &Map<String, Value>) -> Result<&Map<String, Value>, NormalizeError> {
    let hops = route
        .get("hops")
        .ok_or_else(|| invalid_record("payment route lacks hops"))?;
    let hops = hops
        .as_array()
        .ok_or_else(|| invalid_record("payment route hops must be an array"))?;
    for hop in hops {
        if !hop.is_object() {
            return Err(invalid_record("payment route hop must be an object"));
        }
    }
    hops.last()
        .and_then(Value::as_object)
        .ok_or_else(|| invalid_record("payment route must contain a hop"))
}

#[doc = r" The decimal short channel id of the route's first hop, which leaves this node. An absent"]
#[doc = r" `chan_id` is the protobuf default zero, as the gRPC decoder reads it, and names no channel."]
fn first_hop_channel(route: &Map<String, Value>) -> Result<String, NormalizeError> {
    let first = route
        .get("hops")
        .and_then(Value::as_array)
        .and_then(|hops| hops.first())
        .and_then(Value::as_object)
        .ok_or_else(|| invalid_record("payment route must contain a hop"))?;
    if !first.contains_key("chan_id") {
        return Ok(0_u64.to_string());
    }
    native_u64(first, "chan_id").map(|channel| channel.to_string())
}

pub(in crate::normalize) fn route_hop_count(
    route: &Map<String, Value>,
) -> Result<usize, NormalizeError> {
    match route.get("hops") {
        None => Ok(0),
        Some(Value::Array(hops)) => Ok(hops.len()),
        Some(_) => Err(invalid_record("payment route hops must be an array")),
    }
}

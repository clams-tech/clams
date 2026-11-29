#![doc = "Final-hop evidence and profiles for LND payment attempts."]
use super::{
    Amount, ExactAmount, Map, NativeAttemptProfile, NormalizeError, STANDARD, Value, invalid,
    invalid_caused, native_msat, native_u64, parse_hash,
};
use crate::Cause;
use base64::Engine as _;

pub(super) struct FinalHopEvidence {
    pub(super) payment_address: Option<[u8; 32]>,
    pub(super) mpp_total_amount: Option<ExactAmount>,
    pub(super) profile: NativeAttemptProfile,
    pub(super) amp_set_id: Option<[u8; 32]>,
}

pub(super) fn final_hop_evidence(
    final_hop: &Map<String, Value>,
) -> Result<FinalHopEvidence, NormalizeError> {
    let amp_set_id = match final_hop.get("amp_record") {
        None | Some(Value::Null) => None,
        Some(value) if valid_amp_record(value) => Some(amp_set_id(value)?),
        Some(_) => return Err(invalid_record("invalid final-hop amp_record")),
    };
    let mpp = basic_mpp(final_hop)?;
    let blinded_total = if final_hop.contains_key("total_amt_msat") {
        native_u64(final_hop, "total_amt_msat")?
    } else {
        0
    };
    let blinding_point = optional_rest_bytes(final_hop, "blinding_point")?;
    let encrypted_data = optional_rest_bytes(final_hop, "encrypted_data")?;
    final_hop_profile(
        amp_set_id,
        mpp,
        blinded_total,
        blinding_point.as_deref(),
        encrypted_data.as_deref(),
    )
}

#[doc = r" Pure final-hop profile decision shared by the REST JSON and gRPC"]
#[doc = r" protobuf decoders. The inputs are already transport-decoded: the AMP set"]
#[doc = r" ID, the basic-MPP record, and the blinded-route markers."]
pub(super) fn final_hop_profile(
    amp_set_id: Option<[u8; 32]>,
    mpp: Option<([u8; 32], ExactAmount)>,
    blinded_total: u64,
    blinding_point: Option<&[u8]>,
    encrypted_data: Option<&[u8]>,
) -> Result<FinalHopEvidence, NormalizeError> {
    let has_amp = amp_set_id.is_some();
    let has_blinded = blinded_marker(blinded_total, blinding_point, encrypted_data)?;
    if (has_blinded && (has_amp || mpp.is_some())) || (has_amp && mpp.is_none()) {
        return Err(invalid_record("inconsistent final-hop payment profile"));
    }
    let profile = if has_amp {
        NativeAttemptProfile::Amp
    } else if has_blinded {
        NativeAttemptProfile::Blinded
    } else {
        NativeAttemptProfile::Ordinary
    };
    let (payment_address, mpp_total_amount) = mpp.map_or((None, None), |(address, total)| {
        (Some(address), Some(total))
    });
    Ok(FinalHopEvidence {
        payment_address,
        mpp_total_amount,
        profile,
        amp_set_id,
    })
}

fn basic_mpp(
    final_hop: &Map<String, Value>,
) -> Result<Option<([u8; 32], ExactAmount)>, NormalizeError> {
    let Some(mpp) = final_hop.get("mpp_record") else {
        return Ok(None);
    };
    if mpp.is_null() {
        return Ok(None);
    }
    let mpp = mpp
        .as_object()
        .ok_or_else(|| invalid_record("invalid final-hop mpp_record"))?;
    let address = native_base64_32(mpp, "payment_addr")?;
    let total = native_msat(mpp, "total_amt_msat")?;
    if total.into_amount() == Amount::from_msats(0) {
        return Err(invalid_record("MPP total amount must be positive"));
    }
    Ok(Some((address, total)))
}

pub(super) fn valid_amp_record(value: &Value) -> bool {
    let Some(amp) = value.as_object() else {
        return false;
    };
    let child_index = amp.get("child_index").and_then(Value::as_u64);
    native_base64_32(amp, "root_share").is_ok()
        && native_base64_32(amp, "set_id").is_ok()
        && child_index.is_some_and(|index| u32::try_from(index).is_ok())
}

fn amp_set_id(value: &Value) -> Result<[u8; 32], NormalizeError> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid_record("invalid final-hop amp_record"))?;
    native_base64_32(object, "set_id")
}

fn blinded_marker(
    total: u64,
    blinding_point: Option<&[u8]>,
    encrypted_data: Option<&[u8]>,
) -> Result<bool, NormalizeError> {
    if blinding_point.is_some_and(|value| value.len() != 33) {
        return Err(invalid_record("invalid blinded-route blinding point"));
    }
    let has_marker = total > 0 || blinding_point.is_some() || encrypted_data.is_some();
    if has_marker && (total == 0 || encrypted_data.is_none()) {
        return Err(invalid_record("incomplete blinded final-hop evidence"));
    }
    Ok(has_marker)
}

fn optional_rest_bytes(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<Vec<u8>>, NormalizeError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    let value = value
        .as_str()
        .ok_or_else(|| invalid_record(&format!("invalid REST bytes field {field}")))?;
    if value.is_empty() {
        return Ok(None);
    }
    if field == "blinding_point"
        && value.len() == 66
        && let Some(bytes) = crate::bytes32::decode_hex_vec(value)
    {
        return Ok(Some(bytes));
    }
    match STANDARD.decode(value) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) => crate::bytes32::decode_hex_vec(value)
            .map(Some)
            .ok_or_else(|| {
                invalid_record_caused(
                    &format!("invalid REST bytes field {field}"),
                    Cause::from(error),
                )
            }),
    }
}

fn native_base64_32(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<[u8; 32], NormalizeError> {
    let text = object
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid_record(&format!("invalid 32-byte REST field {field}")))?;
    parse_hash(text).map_err(|cause| {
        invalid_record_caused(&format!("invalid 32-byte REST field {field}"), cause)
    })
}

fn invalid_record_caused(detail: &str, cause: Cause) -> NormalizeError {
    invalid_caused(
        super::SourceProtocol::Lnd,
        super::DatasetKind::Payments,
        detail,
        cause,
    )
}

fn invalid_record(detail: &str) -> NormalizeError {
    invalid(
        super::SourceProtocol::Lnd,
        super::DatasetKind::Payments,
        detail,
    )
}

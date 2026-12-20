#![doc = "Normalization of LND invoice HTLCs."]
use super::{
    BTreeMap, DatasetKind, EntityStatus, InvoiceHtlcFact, Map, NormalizeError, SourceLimits,
    SourceProtocol, Value, enforce_limit, invalid, invalid_caused, msat_field, optional_hash_field,
    optional_msat_field, optional_timestamp, optional_u64, text_or_integer_field, u64_field,
};
use crate::Cause;

pub(super) fn decode_lnd_invoice_htlcs(
    object: &Map<String, Value>,
    protocol: SourceProtocol,
    dataset: DatasetKind,
    limits: SourceLimits,
) -> Result<Vec<InvoiceHtlcFact>, NormalizeError> {
    let Some(values) = object.get("htlcs") else {
        return Ok(Vec::new());
    };
    let values = values
        .as_array()
        .ok_or_else(|| invalid(protocol, dataset, "htlcs must be an array"))?;
    let mut by_id = BTreeMap::new();
    let mut active = 0_usize;
    for value in values {
        let htlc = value
            .as_object()
            .ok_or_else(|| invalid(protocol, dataset, "invoice htlc must be an object"))?;
        let channel_id = text_or_integer_field(htlc, "chan_id", protocol, dataset)?;
        let htlc_index = u64_field(htlc, "htlc_index", protocol, dataset)?;
        let amp = htlc.get("amp").and_then(Value::as_object);
        let amp_set_id = amp
            .map(|value| optional_hash_field(value, "set_id", protocol, dataset))
            .transpose()?
            .flatten();
        let amp_child_index = amp
            .map(|value| optional_u32(value, "child_index", protocol, dataset))
            .transpose()?
            .flatten();
        let fact = InvoiceHtlcFact {
            channel_id: channel_id.clone(),
            htlc_index,
            amount: msat_field(htlc, "amt_msat", protocol, dataset)?,
            mpp_total_amount: optional_msat_field(htlc, "mpp_total_amt_msat", protocol, dataset)?,
            amp_set_id,
            amp_child_index,
            accepted_at: optional_timestamp(htlc, "accept_time", protocol, dataset)?,
            resolved_at: optional_timestamp(htlc, "resolve_time", protocol, dataset)?,
            status: nested_status(
                htlc,
                "state",
                protocol,
                dataset,
                &[
                    ("SETTLED", EntityStatus::Complete),
                    ("ACCEPTED", EntityStatus::Pending),
                    ("CANCELED", EntityStatus::Failed),
                ],
            )?,
        };
        record_active_invoice_htlc(fact.status, &mut active, limits, protocol, dataset)?;
        let key = (channel_id, htlc_index, amp_set_id);
        if let Some(previous) = by_id.insert(key, fact.clone())
            && previous != fact
        {
            return Err(invalid(
                protocol,
                dataset,
                &format!("conflicting invoice htlc_index {htlc_index}"),
            ));
        }
    }
    Ok(by_id.into_values().collect())
}

#[doc = "Counts a non-failed invoice HTLC against `SourceLimits::max_edges`."]
#[doc = ""]
#[doc = "Canceled HTLCs have no accounting effect and stay bounded by the payload limit."]
fn record_active_invoice_htlc(
    status: EntityStatus,
    active: &mut usize,
    limits: SourceLimits,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<(), NormalizeError> {
    if status == EntityStatus::Failed {
        return Ok(());
    }
    *active = active
        .checked_add(1)
        .ok_or_else(|| invalid(protocol, dataset, "invoice htlc count overflow"))?;
    enforce_limit(
        "nested records",
        *active,
        u64::try_from(limits.max_edges).unwrap_or(u64::MAX),
    )
}

pub(super) fn nested_status(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
    accepted: &[(&str, EntityStatus)],
) -> Result<EntityStatus, NormalizeError> {
    let source = object
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(protocol, dataset, &format!("missing string {field}")))?;
    accepted
        .iter()
        .find_map(|(name, value)| (*name == source).then_some(*value))
        .ok_or_else(|| invalid(protocol, dataset, &format!("unknown {field} {source}")))
}

pub(super) fn optional_u32(
    object: &Map<String, Value>,
    field: &'static str,
    protocol: SourceProtocol,
    dataset: DatasetKind,
) -> Result<Option<u32>, NormalizeError> {
    optional_u64(object, field, protocol, dataset)?
        .map(|value| {
            u32::try_from(value).map_err(|error| {
                invalid_caused(
                    protocol,
                    dataset,
                    &format!("{field} exceeds u32"),
                    Cause::from(error),
                )
            })
        })
        .transpose()
}

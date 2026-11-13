#![doc = r" Native route and final-hop evidence decoding."]

use super::super::super::{
    Amount, DecodedPaymentRoute, FinalHopEvidence, NormalizeError, final_hop_profile, invalid,
    invalid_caused, route_semantics,
};
use super::super::{DATASET, PROTOCOL};
use super::fields::{msat_field, optional_msat_field};
use crate::Cause;
use lnd_rs::proto::lnrpc::{AmpRecord, Hop, Route};

#[doc = r" Decodes one attempt route, reusing the shared route-amount semantics."]
pub(super) fn decode_route(route: &Route) -> Result<DecodedPaymentRoute, NormalizeError> {
    let Some(final_hop) = route.hops.last() else {
        return Err(invalid(
            PROTOCOL,
            DATASET,
            "payment route must contain a hop",
        ));
    };
    let final_evidence = final_hop_evidence(final_hop)?;
    let gross = msat_field(route.total_amt_msat, "total_amt_msat")?;
    let fee = msat_field(route.total_fees_msat, "total_fees_msat")?;
    let first_hop_amount =
        optional_msat_field(route.first_hop_amount_msat, "first_hop_amount_msat")?;
    let custom_channel_data = !route.custom_channel_data.is_empty();
    let first_hop_channel = route.hops.first().map_or(0, |hop| hop.chan_id).to_string();
    route_semantics(
        gross,
        fee,
        final_evidence,
        first_hop_amount,
        custom_channel_data,
        first_hop_channel,
    )
}

#[doc = r" Decodes final-hop profile evidence using the shared pure profile decision."]
fn final_hop_evidence(hop: &Hop) -> Result<FinalHopEvidence, NormalizeError> {
    let amp_set_id = match &hop.amp_record {
        Some(amp) if valid_amp_record(amp) => {
            Some(amp.set_id.clone().try_into().map_err(|error| {
                invalid_caused(
                    PROTOCOL,
                    DATASET,
                    "invalid final-hop amp_record",
                    Cause::from(error),
                )
            })?)
        }
        Some(_) => return Err(invalid(PROTOCOL, DATASET, "invalid final-hop amp_record")),
        None => None,
    };
    let mpp = match &hop.mpp_record {
        Some(mpp) => {
            let address: [u8; 32] = mpp.payment_addr.clone().try_into().map_err(|error| {
                invalid_caused(
                    PROTOCOL,
                    DATASET,
                    "invalid MPP payment_addr",
                    Cause::from(error),
                )
            })?;
            let total = msat_field(mpp.total_amt_msat, "MPP total_amt_msat")?;
            if total.into_amount() == Amount::from_msats(0) {
                return Err(invalid(
                    PROTOCOL,
                    DATASET,
                    "MPP total amount must be positive",
                ));
            }
            Some((address, total))
        }
        None => None,
    };
    let blinding_point = (!hop.blinding_point.is_empty()).then_some(hop.blinding_point.as_slice());
    let encrypted_data = (!hop.encrypted_data.is_empty()).then_some(hop.encrypted_data.as_slice());
    final_hop_profile(
        amp_set_id,
        mpp,
        hop.total_amt_msat,
        blinding_point,
        encrypted_data,
    )
}

#[doc = r" LND exposes each AMP share as a 32-byte value; the child index is u32."]
const fn valid_amp_record(amp: &AmpRecord) -> bool {
    amp.root_share.len() == 32 && amp.set_id.len() == 32
}

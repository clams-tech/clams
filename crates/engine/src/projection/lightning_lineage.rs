#![doc = r" Source lineage adapters used by both ordinary and explicit Lightning groups."]
#![doc = r""]
#![doc = r" Successful LND payment attempts keep their amounts and the native ID of their first-hop"]
#![doc = r" channel; channel identifiers stay source-native until resolved against the node's channels."]

use clams_journal::lightning::{ChannelId, HtlcLineage, InvoiceHtlcPart, PaymentAttemptAmounts};
use clams_source::EntityStatus;

use super::lightning::amount_msats;

pub(crate) fn payment_attempts(
    fact: &clams_source::PaymentFact,
) -> Result<Vec<PaymentAttemptAmounts>, String> {
    fact.attempts
        .iter()
        .filter(|attempt| attempt.status == EntityStatus::Complete)
        .map(|attempt| {
            let principal = amount_msats(attempt.principal)?;
            let fee = amount_msats(attempt.fee)?;
            let amounts = PaymentAttemptAmounts::try_new(attempt.attempt_id, principal, fee)
                .map_err(|error| error.to_string())?;
            Ok(match attempt.first_hop_channel.as_str() {
                "" | "0" => amounts,
                channel => amounts.with_first_hop_channel(
                    ChannelId::new(channel).map_err(|error| error.to_string())?,
                ),
            })
        })
        .collect()
}

pub(crate) fn invoice_parts(
    fact: &clams_source::InvoiceFact,
) -> Result<Vec<InvoiceHtlcPart>, String> {
    fact.htlcs
        .iter()
        .filter(|htlc| htlc.status == EntityStatus::Complete)
        .map(|htlc| {
            let gross = amount_msats(htlc.amount)?;
            let channel = ChannelId::new(&htlc.channel_id).map_err(|error| error.to_string())?;
            InvoiceHtlcPart::try_new(
                HtlcLineage::new(channel, htlc.htlc_index),
                gross,
                gross,
                0,
                None,
            )
            .map_err(|error| error.to_string())
        })
        .collect()
}

pub(crate) fn forward_lineage(
    fact: &clams_source::ForwardFact,
) -> Result<Option<(HtlcLineage, HtlcLineage)>, String> {
    match (fact.incoming_htlc_id, fact.outgoing_htlc_id) {
        (Some(incoming), Some(outgoing)) => Ok(Some((
            HtlcLineage::new(
                ChannelId::new(&fact.incoming_channel).map_err(|error| error.to_string())?,
                incoming,
            ),
            HtlcLineage::new(
                ChannelId::new(&fact.outgoing_channel).map_err(|error| error.to_string())?,
                outgoing,
            ),
        ))),

        (None | Some(_), None) | (None, Some(_)) => Ok(None),
    }
}

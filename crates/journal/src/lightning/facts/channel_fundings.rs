#![doc = r" Resolves the native channel identifiers of settled Lightning facts to the funding outpoints of the channels they name."]

use super::payments::PaymentParts;
use super::{HtlcLineage, SettledForward, SettledInvoice, SettledPayment};
use crate::instruments::ChannelDirectory;

fn resolve(lineage: &mut HtlcLineage, channels: &ChannelDirectory) {
    lineage.funding = channels.funding(lineage.channel_id.as_str());
}

impl SettledPayment {
    #[doc = r" The same payment with each HTLC part and attempt bound to the funding outpoint of the"]
    #[doc = r" channel the node names for it. Identifiers the node does not report stay unresolved."]
    #[must_use]
    pub fn with_channel_fundings(mut self, channels: &ChannelDirectory) -> Self {
        match &mut self.parts {
            PaymentParts::Unspecified => {}
            PaymentParts::Htlcs(parts) => {
                for part in parts {
                    resolve(&mut part.lineage, channels);
                }
            }
            PaymentParts::Attempts(attempts) => {
                for attempt in attempts {
                    attempt.first_hop = attempt
                        .first_hop_channel()
                        .and_then(|channel| channels.funding(channel.as_str()));
                }
            }
        }
        self
    }
}

impl SettledInvoice {
    #[doc = r" The same invoice with each HTLC part bound to the funding outpoint of its channel."]
    #[must_use]
    pub fn with_channel_fundings(mut self, channels: &ChannelDirectory) -> Self {
        for part in &mut self.htlc_parts {
            resolve(&mut part.lineage, channels);
        }
        self
    }
}

impl SettledForward {
    #[doc = r" The same forward with its incoming and outgoing HTLCs bound to their channels' fundings."]
    #[must_use]
    pub fn with_channel_fundings(mut self, channels: &ChannelDirectory) -> Self {
        for lineage in [&mut self.incoming_htlc, &mut self.outgoing_htlc]
            .into_iter()
            .flatten()
        {
            resolve(lineage, channels);
        }
        self
    }
}

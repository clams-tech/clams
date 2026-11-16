#![doc = r" Which instrument a planned posting moves: a connection's onchain wallet, one channel by its funding outpoint, or its unattributed Lightning activity."]

use std::collections::BTreeMap;

use bitcoin::OutPoint;
use bitcoin::hashes::Hash as _;
use clams_ledger::{ConnectionId, Instrument};

#[doc = r" The provider key of a channel instrument: the funding txid bytes followed by the big-endian vout."]
#[must_use]
pub fn channel_key(funding: OutPoint) -> [u8; 36] {
    let mut key = [0; 36];
    let (txid, vout) = key.split_at_mut(32);
    txid.copy_from_slice(funding.txid.as_byte_array());
    vout.copy_from_slice(&funding.vout.to_be_bytes());
    key
}

#[doc = r" The channel instrument of `connection` funded at `funding`."]
#[must_use]
pub fn channel(connection: ConnectionId, funding: OutPoint) -> Instrument {
    Instrument::channel(connection, channel_key(funding))
}

#[doc = r" The channel instrument when the source names the channel, otherwise the connection's"]
#[doc = r" unattributed instrument. A channel is never guessed."]
#[must_use]
pub fn channel_or_unattributed(connection: ConnectionId, funding: Option<OutPoint>) -> Instrument {
    funding.map_or_else(
        || Instrument::unattributed(connection),
        |funding| channel(connection, funding),
    )
}

#[doc = r" One node's native channel identifiers (LND `chan_id`, Core Lightning short channel IDs, channel"]
#[doc = r" IDs and aliases) mapped to the funding outpoint of the channel they name."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChannelDirectory {
    fundings: BTreeMap<String, OutPoint>,
}

impl ChannelDirectory {
    #[doc = r" Records that `native` names the channel funded at `funding`."]
    pub fn insert(&mut self, native: String, funding: OutPoint) {
        self.fundings.insert(native, funding);
    }

    #[doc = r" The funding outpoint of the channel `native` names, if the node reported it."]
    #[must_use]
    pub fn funding(&self, native: &str) -> Option<OutPoint> {
        self.fundings.get(native).copied()
    }
}

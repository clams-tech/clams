#![doc = "User choices for collaborative principal, fees, burns and missing external input amounts."]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[doc = "One transaction's explicit value shares, applied by the existing accounting planner."]
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Allocation {
    #[doc = "Amounts in satoshis for unavailable external inputs, keyed by canonical txid:vout."]
    #[serde(default)]
    pub prevouts: BTreeMap<String, u64>,
    #[doc = "Principal, fee and burn shares for every participating owned wallet."]
    pub wallets: BTreeMap<String, AllocationShare>,
    #[doc = "Principal transferred between participating owned wallets."]
    #[serde(default)]
    pub internal: Vec<AllocationTransfer>,
    #[doc = "Principal, fee and burn attributed to the outside-scope participants."]
    pub outside: AllocationShare,
}

#[doc = "Principal received and paid outside the scope, plus fee and burn shares."]
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AllocationShare {
    #[doc = "Principal received from the other ownership cohort, in satoshis."]
    pub received_sats: u64,
    #[doc = "Principal paid to the other ownership cohort, in satoshis."]
    pub paid_sats: u64,
    #[doc = "Miner fee paid, in satoshis."]
    pub fee_sats: u64,
    #[doc = "Provably unspendable value attributed to the participant, in satoshis."]
    pub burn_sats: u64,
}

#[doc = "Principal transferred between two participating owned wallets."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AllocationTransfer {
    #[doc = "Wallet supplying the principal."]
    pub from: String,
    #[doc = "Wallet receiving the principal."]
    pub to: String,
    #[doc = "Principal in satoshis."]
    pub amount_sats: u64,
}

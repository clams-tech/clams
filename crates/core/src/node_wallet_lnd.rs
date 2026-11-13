#![doc = r" LND channel closes and their sweeps from node-wallet facts."]
#![doc = r""]
#![doc = r" LND reports no chain movements, so a close rests on its `closedchannels`"]
#![doc = r" row: the close type, opener, capacity and settled balance, and one"]
#![doc = r" resolution per output it resolves. The closing transaction comes from the"]
#![doc = r" user's on-chain source, because `GetTransactions` omits LND's own"]
#![doc = r" commitments. The close releases the channel's running balance, summed from"]
#![doc = r" the archived HTLCs and forwards that crossed it. Owned resolutions become"]
#![doc = r" claims a later sweep consumes, wallet outputs are delivered value, and the"]
#![doc = r" balance no owned output carries is the close cost. Every closing output must be explained (BOLT 2 and"]
#![doc = r" 3): at most one output may remain for the peer's balance. Each HTLC"]
#![doc = r" output is checked against the node's payment, invoice and forward status"]
#![doc = r" under BOLT 5, with that status named as an assumption. A sweep consumes"]
#![doc = r" reported claims and wallet inputs into wallet outputs; an anchor spend does"]
#![doc = r" the same without claims. A breach"]
#![doc = r" close of a channel the peer opened credits the settled balance; outputs its"]
#![doc = r" wallet transactions spend are claims, the value above the balance is"]
#![doc = r" penalty income, and the justice spend's fee is a penalty fee. Breaches of"]
#![doc = r" channels this side opened, dual-funded channels and legacy (non-anchor)"]
#![doc = r" second-stage HTLC claims remain in review."]

mod breach;
mod claim_spend;
mod close;
mod resolution;
mod review;
mod types;

pub use claim_spend::prepare_lnd_claim_spend;
pub use close::prepare_lnd_close;
pub use review::{LndBreachReview, LndResolutionReview, LndReview, LndSpendReview};

pub use types::{
    LndChannelHistory, LndClaimSpendFacts, LndCloseFacts, LndClosedChannel, LndLifecycle,
    LndLifecycleError, LndNode, LndResolution,
};


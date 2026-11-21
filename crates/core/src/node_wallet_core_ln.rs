#![doc = r" Core Lightning wallet receipts and channel closes from node-wallet facts."]
#![doc = r""]
#![doc = r" The caller supplies one consensus transaction from the node's retained"]
#![doc = r" `listtransactions` snapshot, its reported height, the run's reported tip,"]
#![doc = r" every outpoint `listfunds(spent=true)` reports, the retained chain moves and"]
#![doc = r" the funding outpoints of the node's channel records. Unconfirmed rows are"]
#![doc = r" pending and transactions touching neither the wallet nor a channel are not"]
#![doc = r" node activity. A receipt is the outputs `listfunds` reports as the wallet's,"]
#![doc = r" with inputs outside the wallet, at the time of the node's deposit. A close needs one"]
#![doc = r" `channel_close` debit for a known channel: its owned wallet deposits are"]
#![doc = r" delivered value, its channel-account credits are claims awaiting a later"]
#![doc = r" spend, and the remainder is the close cost. A claim spend consumes reported"]
#![doc = r" claims and wallet withdrawals into wallet deposits and continuation claims;"]
#![doc = r" an anchor spend does the same without claims. A close by a revoked"]
#![doc = r" commitment follows the node's breach report: `penalty` channel credits are"]
#![doc = r" claims taken from the peer, with value above the channel balance booked as"]
#![doc = r" penalty income and the justice spend's fee as a penalty fee; `penalized`"]
#![doc = r" external deposits are outputs the peer took, booked as a penalty loss."]
#![doc = r" Stolen or burned value and wallet-sponsored closes remain in review."]
#![doc = r" Openings use [`crate::node_wallet_funding`]."]

mod breach;
mod claim_spend;
mod close;
mod prepare;
mod receipt;
mod types;
mod value;
mod withdrawal;
pub use withdrawal::wallet_withdrawal;


pub use prepare::prepare_node_wallet_core_ln;
pub use types::{CoreLnLifecycle, CoreLnLifecycleError, CoreLnLifecycleFacts, CoreLnReview};

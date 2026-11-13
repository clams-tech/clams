#![doc = "Electrum sync onto the compact chain archive: one session, pipelined requests, one checkpoint per round."]
mod error;
mod fold;
mod known;
mod lookup;
mod refresh;
mod reorg;
mod rpc;
mod scan;
mod session;
mod sync;


pub use error::ElectrumSyncError;
pub(crate) use lookup::{fetch_transactions, lookup_transactions};
pub use sync::{ElectrumSyncLimits, ElectrumSyncSpec, sync_electrum};

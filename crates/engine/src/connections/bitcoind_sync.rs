#![doc = "Bitcoin Core sync onto the compact chain archive: ranged `scanblocks`, batched verbose blocks, one checkpoint per pass."]
mod cursor;
mod error;
mod fork;
mod gathered;
mod lookup;
mod refresh;
mod round;
mod rpc;
mod scan;
mod session;
mod sync;
mod window;


pub(crate) use error::BitcoindSyncError;
pub(crate) use lookup::lookup_transactions;
pub(crate) use sync::{BitcoindSyncLimits, BitcoindSyncSpec, sync_bitcoind};

#![doc = r" Exchange-rate sync and lookup, independent of accounting data. `Engine::sync_rates` is the only operation that touches the network for rates."]

mod browse;
mod convert;
mod error;
mod lookup;
mod store;
mod sync;

pub use error::RatesError;
pub use lookup::{RateCoverage, RateLookup};
pub use sync::{MAX_TRACKED_PAIRS, RateSyncReceipt, RateSyncRequest};

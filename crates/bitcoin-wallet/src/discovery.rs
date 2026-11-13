#![doc = r" Validated discovery targets and gap limits that bound a wallet script scan."]

mod bounds;
pub use bounds::{DiscoveryTarget, GapLimit, GapLimitError, MAX_GAP_LIMIT};

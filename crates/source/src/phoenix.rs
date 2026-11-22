#![doc = r" Bounded Phoenix and Phoenixd wallet-payment CSV evidence."]

mod decode;
mod row;
mod types;

pub use decode::{
    decode_payment_history, decode_payment_history_with_mapping, payment_history_mapping,
};
pub use types::*;

#[doc = "Returns the wallet-scoped native row identity, independent of payment kind and source revision."]
#[must_use]
pub fn statement_event_id(wallet: clams_ledger::ConnectionId, native_id: &str) -> String {
    format!("phoenix:{wallet}:{native_id}")
}

#![doc = "Interprets Bitcoin, Lightning, channel lifecycle, managed-wallet, trade and (with the `liquid` feature) Liquid evidence into account-independent posting plans. Deterministic rules assign accounts and `clams-ledger` validates balance per asset. It performs no wallet access, network requests, file loading, persistence, rate lookup or report rendering."]
#[doc = "Version of the journaling rules: raise it whenever a change alters the journals produced from unchanged inputs, so generations built by older rules are rebuilt."]
pub const RULES_VERSION: &str = "20";

mod activity;
pub mod artifact;
pub mod bitcoin;
pub mod channel;
pub mod decisions;
mod envelope;
mod fingerprint_encoding;
pub mod frame;
mod id_serde;
mod index;
pub mod instruments;
mod journalize;
pub mod lightning;
pub mod lightning_policy;
#[cfg(feature = "liquid")]
pub mod liquid;
pub mod managed;
pub mod movement;
pub mod plugin;
pub mod rules;
pub mod statement;
pub mod trade;
pub mod transfer;

#[cfg(feature = "liquid")]
pub use elements;

pub use activity::{
    AccountRole, ActivityKind, ActivityKindError, BitcoinActivityKind, ChannelActivityKind,
    JournalPlan, LightningActivityKind, LiquidActivityKind, ManagedActivityKind, ManagedHolding,
    PostingIntent,
};
pub(crate) use envelope::PlanEventKind;
pub use envelope::{
    JournalEnvelope, JournalKind, JournalKindError, JournalOrigin, JournalOriginError,
    JournalSourceDetails,
};
pub use index::{IndexConversionError, serialized_index, slice_position};
pub use journalize::{
    JournalizeError, JournalizeOutcome, JournalizedActivity, LightningJournalizeOutcome,
    PostingMapping, apply_account_rules, journalize_bitcoin_transaction, journalize_lightning,
    journalize_lightning_activity, journalize_observed_payment_part,
};

#![doc = r" Portable retained inputs for offline Bitcoin transaction processing."]
#![doc = r""]
#![doc = r" The sole scope applies to every record in a stream. Assertions remain separate"]
#![doc = r" from native observations and carry their original supporting payloads. This"]
#![doc = r" codec validates transport bounds, not the truth of caller assertions."]
mod active_spend;
mod chain_movement;
mod closing;
mod codec;
mod funding;
mod funding_validation;
mod inputs;
pub use active_spend::*;
pub use chain_movement::*;
pub use closing::*;
pub use codec::*;
pub use funding::*;
pub use funding_validation::*;
pub use inputs::*;

use clams_ledger::ConnectionId;
use clams_source::Timestamp;
use serde::{Deserialize, Serialize};

#[doc = r" Immutable reference within the retained stream or caller's supporting archive."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveEvidence {
    #[doc = r" Explicit observing source."]
    pub source: String,
    #[doc = r" Immutable record identity; aliases retain distinct identities."]
    pub record: String,
}

#[doc = r" Portable exact transaction output identity."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveOutPoint {
    #[doc = r" Canonical displayed Bitcoin transaction identifier."]
    pub txid: String,
    #[doc = r" Output index."]
    pub vout: u32,
}

#[doc = r" A source alias and the logical wallet it observes."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveSourceWallet {
    #[doc = r" Source identity used by retained evidence references."]
    pub source: String,
    #[doc = r" Logical accounting owner."]
    #[serde(with = "codec::connection_id")]
    pub wallet: ConnectionId,
}

#[doc = r" The single immutable evidence scope for one retained stream."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BitcoinArchiveScope {
    #[doc = r" Changes whenever any input or assertion changes."]
    pub snapshot: ArchiveEvidence,
    #[doc = r" Bitcoin network name, parsed by the consumer."]
    pub network: String,
    #[doc = r" All observing sources and explicit wallet aliases."]
    pub sources: Vec<ArchiveSourceWallet>,
    #[doc = r" Authorized evidence providers; these identities never establish wallet ownership."]
    pub providers: Vec<String>,
    #[doc = r" Inclusive requested interval start, or unbounded."]
    pub range_start: Option<Timestamp>,
    #[doc = r" Exclusive requested interval end, or unbounded."]
    pub range_end: Option<Timestamp>,
    #[doc = r" Explicit transaction-history coverage; independent of channel/spend coverage."]
    pub transaction_history_complete: bool,
}

#[doc = r" One complete retained input; records are never replaced by their decoded facts."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum BitcoinArchiveRecord {
    #[doc = r" Exactly one scope must precede all other stream records."]
    Scope(BitcoinArchiveScope),
    #[doc = r" Original native raw transaction observation."]
    NativeTransaction(NativeTransactionInput),
    #[doc = r" Source-neutral full transaction with distinct sync provenance."]
    Transaction(TransactionInput),
    #[doc = r" Full parent consensus transaction and its original archived evidence."]
    PreviousTransaction(PreviousTransactionInput),
    #[doc = r" Outputs one transaction spends, as the trusted chain source reported them."]
    SpentOutputs(SpentOutputsInput),
    #[doc = r" Explicit source-specific ownership assertion, including negative assertions."]
    Ownership(OwnershipInput),
    #[doc = r" Explicit economic purpose, independent of script ownership."]
    Purpose(PurposeInput),
    #[doc = r" Caller-established active-chain confirmation, never native height inference."]
    Confirmation(ConfirmationInput),
    #[doc = r" Original channel record, including unsupported or malformed contents."]
    Channel(ChannelInput),
    #[doc = r" Separate historical channel-index coverage assertion."]
    ChannelCoverage(CoverageInput),
    #[doc = r" Explicit snapshot-bound candidate spend-set assertion."]
    SpendSet(SpendSetInput),
    #[doc = r" Additional immutable supporting contents referenced by assertions."]
    Support(SupportInput),
    #[doc = r" Typed funding application retained for a later funding-aware consumer."]
    FundingApplication(FundingApplicationInput),
    #[doc = r" Typed cooperative closing application retained for durable archive."]
    ClosingApplication(Box<ClosingApplicationInput>),
    #[doc = r" Original CLN chain movement retained under its source identity."]
    ChainMovement(ChainMovementInput),
}

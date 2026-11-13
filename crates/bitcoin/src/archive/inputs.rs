#![doc = r" Archive input types for Bitcoin transactions, spent outputs and ownership targets."]
use super::{ArchiveEvidence, ArchiveOutPoint};
use clams_source::{OriginalPayload, Timestamp};
use serde::{Deserialize, Serialize};

#[doc = r" Native raw transaction response shape."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveTransactionKind {
    #[doc = r" CLN `listtransactions.transactions[]`."]
    ClnListTransactions,
    #[doc = r" LND `GetTransactions.transactions[]`."]
    LndGetTransactions,
}
#[doc = r" Original native transaction object."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeTransactionInput {
    #[doc = r" Immutable original identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Exact native response shape."]
    pub kind: ArchiveTransactionKind,
    #[doc = r" Unmodified original source contents and metadata."]
    pub payload: OriginalPayload,
}
#[doc = r" Source-neutral full transaction retained without fabricating a native node record."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransactionInput {
    #[doc = r" Explicit wallet-feed observation identity, mapped by the archive scope."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Expected canonical transaction identifier."]
    pub txid: String,
    #[doc = r" Independent original provider fetch identity."]
    pub acquisition: ArchiveEvidence,
    #[doc = r" Authoritative full consensus encoding including witnesses, and original metadata."]
    pub payload: OriginalPayload,
}
#[doc = r" Full parent transaction, independent of whether it belongs to the report."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreviousTransactionInput {
    #[doc = r" Original fetch identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Full consensus encoding, including witnesses, as lowercase hexadecimal in JSON."]
    #[serde(with = "clams_source::hex_json")]
    pub transaction: Vec<u8>,
    #[doc = r" Original fetch contents."]
    pub payload: OriginalPayload,
}
#[doc = r" One output a transaction spends, as the trusted chain source reported it."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveSpentOutput {
    #[doc = r" The spent output's identity, equal to the spending input's previous output."]
    pub outpoint: ArchiveOutPoint,
    #[doc = r" Exact output value in satoshis."]
    pub value_sats: u64,
    #[doc = r" Exact output script, as lowercase hexadecimal in JSON."]
    #[serde(with = "clams_source::hex_json")]
    pub script_pubkey: Vec<u8>,
}
#[doc = r" Every output one transaction spends, reported with it by the trusted chain source."]
#[doc = r""]
#[doc = r" `outputs` lists one entry per non-null input of the spending transaction, in"]
#[doc = r" input order. Archive binds it to the spending transaction before use."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpentOutputsInput {
    #[doc = r" Canonical identifier of the spending transaction."]
    pub txid: String,
    #[doc = r" Original fetch identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" The spent outputs in spending-input order."]
    pub outputs: Vec<ArchiveSpentOutput>,
    #[doc = r" Original source contents that reported the spent outputs."]
    pub payload: OriginalPayload,
}
#[doc = r" Exact ownership assertion target."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveOwnershipTarget {
    #[doc = r" One exact output."]
    OutPoint(ArchiveOutPoint),
    #[doc = r" Exact script bytes, without address-based heuristics, as lowercase hexadecimal in JSON."]
    Script(#[serde(with = "clams_source::hex_json")] Vec<u8>),
}
#[doc = r" One source's explicit ownership assertion."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnershipInput {
    #[doc = r" The evidence source identifies the asserting wallet through the scope."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Exact asserted target."]
    pub target: ArchiveOwnershipTarget,
    #[doc = r" True means owned by this source's wallet; false means explicitly not owned."]
    pub owned: bool,
    #[doc = r" Retained supporting assertion contents."]
    pub payload: OriginalPayload,
}
#[doc = r" Input or output whose economic purpose is asserted."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchivePurposeTarget {
    #[doc = r" Input identified by its exact previous output."]
    Input(ArchiveOutPoint),
    #[doc = r" Output index in the named transaction."]
    Output(u32),
}
#[doc = r" Portable explicit economic purpose; specialized values prohibit ordinary fallback."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchivePurpose {
    #[doc = r" Ordinary wallet value."]
    Ordinary,
    #[doc = r" Purpose remains unresolved."]
    Unknown,
    #[doc = r" Provably unspendable output; invalid as an input purpose."]
    Burn,
    #[doc = r" Channel funding."]
    ChannelFunding,
    #[doc = r" Channel settlement or claim."]
    ChannelClaim,
    #[doc = r" Channel HTLC."]
    ChannelHtlc,
    #[doc = r" Channel anchor."]
    ChannelAnchor,
}
#[doc = r" Retained purpose assertion, separate from immutable transaction bytes."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurposeInput {
    #[doc = r" Named transaction."]
    pub txid: String,
    #[doc = r" Exact component."]
    pub target: ArchivePurposeTarget,
    #[doc = r" Asserted economic use."]
    pub purpose: ArchivePurpose,
    #[doc = r" Supporting identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Supporting contents."]
    pub payload: OriginalPayload,
}
#[doc = r" Explicit active-chain inclusion assertion; native observed heights are insufficient."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmationInput {
    #[doc = r" Confirmed transaction."]
    pub txid: String,
    #[doc = r" Active-chain block identifier."]
    pub block_hash: String,
    #[doc = r" Active-chain block height."]
    pub height: u32,
    #[doc = r" Block timestamp."]
    pub timestamp: Timestamp,
    #[doc = r" Supporting chain evidence identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Supporting chain evidence contents."]
    pub payload: OriginalPayload,
}
#[doc = r" Native channel response shape."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArchiveChannelKind {
    #[doc = r" CLN current channel."]
    ClnPeerChannel,
    #[doc = r" CLN closed channel."]
    ClnClosedChannel,
    #[doc = r" LND current channel."]
    LndOpenChannel,
    #[doc = r" LND closed channel."]
    LndClosedChannel,
}
#[doc = r" Retained native channel routing object."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelInput {
    #[doc = r" Original identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Native response shape."]
    pub kind: ArchiveChannelKind,
    #[doc = r" Original contents, including unsupported fields."]
    pub payload: OriginalPayload,
}
#[doc = r" Channel-index coverage of the sole stream scope and immutable snapshot."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoverageInput {
    #[doc = r" True asserts all relevant current and historical candidates were indexed."]
    pub complete: bool,
    #[doc = r" Supporting enumeration identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Supporting enumeration contents."]
    pub payload: OriginalPayload,
}
#[doc = r" One candidate in a retained spend-set assertion."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveSpendCandidate {
    #[doc = r" Candidate transaction identifier."]
    pub txid: String,
    #[doc = r" Retained observation supporting this candidate."]
    pub evidence: ArchiveEvidence,
}
#[doc = r" All asserted candidate spends of one output in the sole stream snapshot."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpendSetInput {
    #[doc = r" Queried previous output."]
    pub outpoint: ArchiveOutPoint,
    #[doc = r" Explicit completeness assertion; absence never means complete."]
    pub complete: bool,
    #[doc = r" Candidate observations, including aliases and conflicts."]
    pub candidates: Vec<ArchiveSpendCandidate>,
    #[doc = r" Supporting query identity."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Supporting query contents."]
    pub payload: OriginalPayload,
}
#[doc = r" Retained supporting source contents."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupportInput {
    #[doc = r" Immutable reference."]
    pub evidence: ArchiveEvidence,
    #[doc = r" Exact contents and original metadata."]
    pub payload: OriginalPayload,
}

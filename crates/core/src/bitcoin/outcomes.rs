#![doc = "Bitcoin normalization outcomes and conflict targets."]
use super::BitcoinNormalizationProvenance;
use ::bitcoin::{OutPoint, Txid};
use clams_bitcoin::EvidenceRef;
use clams_journal::bitcoin::{FactsError, TransactionObservation};
use thiserror::Error;

#[doc = r" A transaction location whose ownership assertions conflict."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OwnershipConflictTarget {
    #[doc = r" An input's previous output."]
    Input(OutPoint),
    #[doc = r" A current transaction output."]
    Output(u32),
}

#[doc = r" A transaction location whose purpose assertions conflict."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PurposeConflictTarget {
    #[doc = r" An input's previous output."]
    Input(OutPoint),
    #[doc = r" A current transaction output."]
    Output(u32),
}

impl std::fmt::Display for PurposeConflictTarget {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input(previous_output) => write!(formatter, "input {previous_output}"),
            Self::Output(index) => write!(formatter, "output {index}"),
        }
    }
}

#[doc = r" Evidence gap or conflict found while normalizing a transaction."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BitcoinNormalizationIssue {
    #[doc = r" Neither the spent output nor its creating transaction was supplied."]
    MissingPreviousOutput {
        #[doc = r" Missing previous output."]
        outpoint: OutPoint,
    },
    #[doc = "The amount or locking script of a spent output is unresolved."]
    AmbiguousPreviousOutput {
        #[doc = "The unresolved previous output."]
        outpoint: OutPoint,
    },
    #[doc = r" A supplied previous transaction does not contain the referenced output."]
    PreviousOutputIndexOutOfBounds {
        #[doc = r" Referenced previous output."]
        outpoint: OutPoint,
        #[doc = r" Number of outputs in the supplied previous transaction."]
        output_count: usize,
    },
    #[doc = r" Ownership assertions cannot be combined safely."]
    OwnershipConflict {
        #[doc = r" Conflicted input or output."]
        target: OwnershipConflictTarget,
    },
    #[doc = r" Ownership is not established across the complete wallet scope."]
    UnknownOwnership {
        #[doc = r" Unresolved input or output."]
        target: OwnershipConflictTarget,
    },
    #[doc = r" No explicit ordinary or specialized input purpose is established."]
    UnknownInputPurpose {
        #[doc = r" Input lacking purpose evidence."]
        previous_output: OutPoint,
    },
    #[doc = r" No explicit ordinary or specialized output purpose is established."]
    UnknownOutputPurpose {
        #[doc = r" Output lacking purpose evidence."]
        vout: u32,
    },
}

impl std::fmt::Display for OwnershipConflictTarget {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input(previous_output) => write!(formatter, "input {previous_output}"),
            Self::Output(index) => write!(formatter, "output {index}"),
        }
    }
}

impl std::fmt::Display for BitcoinNormalizationIssue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingPreviousOutput { outpoint } => {
                write!(formatter, "previous output {outpoint} was not supplied")
            }
            Self::AmbiguousPreviousOutput { outpoint } => write!(
                formatter,
                "previous output {outpoint} has no unique amount and locking script; supply its creating transaction or correct the spent output"
            ),
            Self::PreviousOutputIndexOutOfBounds {
                outpoint,
                output_count,
            } => write!(
                formatter,
                "previous output {outpoint} is beyond its transaction's {output_count} outputs"
            ),
            Self::OwnershipConflict { target } => {
                write!(formatter, "ownership of {target} conflicts")
            }
            Self::UnknownOwnership { target } => {
                write!(formatter, "ownership of {target} is unknown")
            }
            Self::UnknownInputPurpose { previous_output } => {
                write!(
                    formatter,
                    "input {previous_output} has no established purpose"
                )
            }
            Self::UnknownOutputPurpose { vout } => {
                write!(formatter, "output {vout} has no established purpose")
            }
        }
    }
}

#[doc = r" Result of evidence normalization, before journal reconciliation or planning."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BitcoinNormalization {
    #[doc = r" All transaction values are bound to raw transactions."]
    #[doc = r""]
    #[doc = r" Issues may still require review before the observation can be posted."]
    Bound {
        #[doc = r" Transaction-bound journal evidence."]
        observation: Box<TransactionObservation>,
        #[doc = r" Source evidence retained for audit."]
        provenance: BitcoinNormalizationProvenance,
        #[doc = r" Non-fatal evidence gaps, including unknown ownership or purpose."]
        issues: Vec<BitcoinNormalizationIssue>,
    },
    #[doc = r" Transaction binding could not be completed."]
    Incomplete {
        #[doc = r" The transaction ID derived from the supplied raw transaction."]
        txid: Txid,
        #[doc = r" Evidence retained even though binding is incomplete."]
        provenance: BitcoinNormalizationProvenance,
        #[doc = r" All input and output gaps found during this normalization pass."]
        issues: Vec<BitcoinNormalizationIssue>,
    },
}

#[doc = r" Invalid normalization input or invalid transaction-bound monetary facts."]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum BitcoinNormalizationError {
    #[doc = "An allocation wallet is not a connection UUID."]
    #[error("allocation wallet `{value}` is invalid; use the connection UUID")]
    AllocationWallet {
        #[doc = "The supplied wallet identity."]
        value: String,
        #[doc = "The UUID parsing failure."]
        #[source]
        source: clams_ledger::IdError,
    },
    #[doc = r" Ownership and previous-transaction evidence refer to different networks."]
    #[error("ownership network {ownership} differs from inventory network {inventory}")]
    OwnershipNetworkMismatch {
        #[doc = r" Network bound to ownership claims."]
        ownership: bitcoin::Network,
        #[doc = r" Network bound to previous transactions."]
        inventory: bitcoin::Network,
    },
    #[doc = r" A configured resource limit is zero."]
    #[error("normalization limit {limit} must be nonzero")]
    ZeroLimit {
        #[doc = r" Name of the zero limit."]
        limit: &'static str,
    },
    #[doc = r" The raw transaction exceeds the configured byte bound."]
    #[error("transaction size {actual} exceeds normalization limit {maximum}")]
    TransactionTooLarge {
        #[doc = r" Consensus-encoded transaction byte size."]
        actual: usize,
        #[doc = r" Configured byte limit."]
        maximum: usize,
    },
    #[doc = r" The total purpose claim count exceeds the configured bound."]
    #[error("purpose claim count {actual} exceeds normalization limit {maximum}")]
    TooManyPurposeClaims {
        #[doc = r" Submitted claim count."]
        actual: usize,
        #[doc = r" Configured claim limit."]
        maximum: usize,
    },
    #[doc = r" Retained audit evidence exceeds the configured aggregate bound."]
    #[error("evidence reference count exceeds normalization limit {maximum}")]
    TooManyEvidenceReferences {
        #[doc = r" Configured aggregate retained-reference limit."]
        maximum: usize,
    },
    #[doc = r" The current observation names a source with no wallet mapping."]
    #[error("transaction observation source {observer} has no logical wallet mapping")]
    UnmappedObservationSource {
        #[doc = r" Source absent from the wallet-source mapping."]
        observer: clams_bitcoin::SourceId,
    },
    #[doc = r" An input purpose claim does not identify an input in the transaction."]
    #[error("purpose claim identifies absent transaction input {previous_output}")]
    UnknownInputPurposeTarget {
        #[doc = r" Outpoint absent from the raw transaction inputs."]
        previous_output: OutPoint,
    },
    #[doc = r" An output purpose claim does not identify an output in the transaction."]
    #[error("purpose claim identifies absent transaction output {vout}")]
    UnknownOutputPurposeTarget {
        #[doc = r" Output index absent from the raw transaction."]
        vout: u32,
    },
    #[doc = r" An output purpose index does not fit this platform's addressable range."]
    #[error("purpose claim output index exceeds the platform index range")]
    OutputIndexRange(#[from] std::num::TryFromIntError),
    #[doc = r" A coinbase input cannot produce journal input facts to carry a purpose."]
    #[error("coinbase input purpose claims are not supported")]
    CoinbaseInputPurposeClaim,
    #[doc = r" Explicit non-unknown assertions disagree for one input or output."]
    #[error("purpose assertions conflict for {target}")]
    ConflictingPurposes {
        #[doc = r" Input or output with contradictory assertions."]
        target: PurposeConflictTarget,
        #[doc = r" Sorted, deduplicated records supporting the incompatible assertions."]
        evidence: Vec<EvidenceRef>,
    },
    #[doc = r" Transaction-bound journal facts are invalid."]
    #[error("invalid transaction-bound Bitcoin facts for {txid}: {source}")]
    InvalidTransactionFacts {
        #[doc = r" Transaction whose binding failed."]
        txid: Txid,
        #[doc = r" Journal fact invariant that failed."]
        #[source]
        source: FactsError,
    },
    #[doc = r" Previous-output inventory resolution failed."]
    #[error(transparent)]
    Prevout(#[from] clams_bitcoin::PrevoutError),
}

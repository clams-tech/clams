#![doc = r" Records."]

use bitcoin::{BlockHash, Transaction};
use clams_ledger::Timestamp;
use thiserror::Error;

use crate::EvidenceRef;
#[doc = r" A source-supplied position for a transaction in the Bitcoin chain."]
#[doc = r""]
#[doc = r" This type records evidence supplied by a caller. It does not prove that the"]
#[doc = r" block belongs to the active chain."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChainConfirmation {
    pub(super) block_hash: BlockHash,
    pub(super) height: u32,
    pub(super) timestamp: Timestamp,
}

impl std::fmt::Display for ChainConfirmation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "block {} at height {} ({})",
            self.block_hash,
            self.height,
            self.timestamp.to_rfc3339()
        )
    }
}

impl ChainConfirmation {
    #[doc = r" Creates source-supplied confirmation evidence."]
    #[must_use]
    pub const fn new(block_hash: BlockHash, height: u32, timestamp: Timestamp) -> Self {
        Self {
            block_hash,
            height,
            timestamp,
        }
    }

    #[doc = r" Returns the block hash asserted by the source."]
    #[must_use]
    pub const fn block_hash(&self) -> BlockHash {
        self.block_hash
    }

    #[doc = r" Returns the asserted block height."]
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    #[doc = r" Returns the asserted block timestamp."]
    #[must_use]
    pub const fn timestamp(&self) -> Timestamp {
        self.timestamp
    }
}

#[doc = r" One source observation of a full Bitcoin transaction."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransactionRecord<'a> {
    pub(super) transaction: &'a Transaction,
    pub(super) evidence: EvidenceRef,
    pub(super) confirmation: Option<ChainConfirmation>,
}

impl<'a> TransactionRecord<'a> {
    #[doc = r" Creates a transaction observation from caller-supplied evidence."]
    #[must_use]
    pub const fn new(
        transaction: &'a Transaction,
        evidence: EvidenceRef,
        confirmation: Option<ChainConfirmation>,
    ) -> Self {
        Self {
            transaction,
            evidence,
            confirmation,
        }
    }

    #[doc = r" Returns the full borrowed transaction."]
    #[must_use]
    pub const fn transaction(&self) -> &'a Transaction {
        self.transaction
    }

    #[doc = r" Returns the identity of the source evidence."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }

    #[doc = r" Returns confirmation evidence when the source supplied it."]
    #[must_use]
    pub const fn confirmation(&self) -> Option<ChainConfirmation> {
        self.confirmation
    }
}

#[doc = r" Resource bounds applied before an inventory builds indexes or hashes transactions."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InventoryLimits {
    pub(super) max_records: usize,
    pub(super) max_transaction_bytes: usize,
}

impl InventoryLimits {
    #[doc = r" Creates explicit inventory resource limits."]
    #[must_use]
    pub const fn new(max_records: usize, max_transaction_bytes: usize) -> Self {
        Self {
            max_records,
            max_transaction_bytes,
        }
    }

    #[doc = r" Returns the largest accepted input record count."]
    #[must_use]
    pub const fn max_records(&self) -> usize {
        self.max_records
    }

    #[doc = r" Returns the largest accepted serialized transaction size."]
    #[must_use]
    pub const fn max_transaction_bytes(&self) -> usize {
        self.max_transaction_bytes
    }
}

impl Default for InventoryLimits {
    fn default() -> Self {
        Self::new(100_000, crate::MAX_TRANSACTION_BYTES)
    }
}

#[doc = r" Failure to construct a bounded, internally consistent inventory."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum InventoryError {
    #[doc = r" The caller supplied more observations than the configured bound."]
    #[error("transaction record count {count} exceeds inventory limit {max}")]
    RecordLimitExceeded {
        #[doc = r" Supplied observation count."]
        count: usize,
        #[doc = r" Configured maximum observation count."]
        max: usize,
    },
    #[doc = r" A serialized transaction exceeds the configured per-transaction bound."]
    #[error("transaction record {record_index} is {size} bytes, exceeding limit {max}")]
    TransactionTooLarge {
        #[doc = r" Position of the record in the supplied input."]
        record_index: usize,
        #[doc = r" Consensus-encoded transaction size including witness data."]
        size: usize,
        #[doc = r" Configured maximum transaction size."]
        max: usize,
    },
    #[doc = r" A spent output's value and script exceed the per-transaction bound."]
    #[error("spent output record {record_index} is {size} bytes, exceeding limit {max}")]
    SpentOutputTooLarge {
        #[doc = r" Position of the record in the supplied spent-output input."]
        record_index: usize,
        #[doc = r" Consensus-encoded output size."]
        size: usize,
        #[doc = r" Configured maximum transaction size."]
        max: usize,
    },
    #[doc = r" One evidence identity was reused for contradictory facts."]
    #[error("evidence identity {evidence} identifies conflicting transaction facts")]
    EvidenceConflict {
        #[doc = r" Reused evidence identity."]
        evidence: EvidenceRef,
    },
}

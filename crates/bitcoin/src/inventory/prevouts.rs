#![doc = r" Prevouts."]

use std::sync::Arc;

use bitcoin::{OutPoint, TxOut};
use thiserror::Error;

use crate::EvidenceRef;

#[doc = r" Failure to resolve one previous output."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum PrevoutError {
    #[doc = r" No source supplied the previous output or its creating transaction."]
    #[error("previous output {outpoint} is missing")]
    MissingOutput {
        #[doc = r" Missing previous output."]
        outpoint: OutPoint,
    },
    #[doc = "The retained observations do not determine the amount and script of this output."]
    #[error(
        "previous output {outpoint} is ambiguous; supply its creating transaction or correct the spent output"
    )]
    AmbiguousOutput {
        #[doc = "The unresolved previous output."]
        outpoint: OutPoint,
        #[doc = "The source observations for this output."]
        evidence: Vec<EvidenceRef>,
    },
    #[doc = r" The transaction exists but does not contain the requested output index."]
    #[error("previous output {outpoint} is outside transaction output count {output_count}")]
    OutputIndexOutOfBounds {
        #[doc = r" Requested previous output."]
        outpoint: OutPoint,
        #[doc = r" Number of outputs in the supplied previous transaction."]
        output_count: usize,
        #[doc = r" All source identities that supplied the previous transaction."]
        evidence: Vec<EvidenceRef>,
    },
}

#[doc = r" A resolved previous output with its source evidence."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPrevout<'a> {
    pub(super) outpoint: OutPoint,
    pub(super) output: &'a TxOut,
    pub(super) evidence: Arc<[EvidenceRef]>,
}

impl<'a> ResolvedPrevout<'a> {
    #[doc = r" Returns the resolved outpoint without narrowing its `u32` output index."]
    #[must_use]
    pub const fn outpoint(&self) -> OutPoint {
        self.outpoint
    }

    #[doc = r" Returns the referenced transaction output."]
    #[must_use]
    pub const fn output(&self) -> &'a TxOut {
        self.output
    }

    #[doc = r" Returns all supporting source identities in sorted, deduplicated order."]
    #[must_use]
    pub fn evidence(&self) -> &[EvidenceRef] {
        &self.evidence
    }
}

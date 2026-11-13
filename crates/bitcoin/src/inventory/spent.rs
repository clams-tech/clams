#![doc = r" Previous outputs observed without their full creating transaction."]

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{OutPoint, TxOut};

use crate::EvidenceRef;

#[doc = r" One source observation of the output a transaction input spends."]
#[doc = r""]
#[doc = r" A trusted chain source reports the spent output's value and script with the"]
#[doc = r" spending transaction, so the creating transaction need not be fetched."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpentOutputRecord {
    pub(super) outpoint: OutPoint,
    pub(super) output: TxOut,
    pub(super) evidence: EvidenceRef,
}

impl SpentOutputRecord {
    #[doc = r" Creates a spent-output observation from caller-supplied evidence."]
    #[must_use]
    pub const fn new(outpoint: OutPoint, output: TxOut, evidence: EvidenceRef) -> Self {
        Self {
            outpoint,
            output,
            evidence,
        }
    }

    #[doc = r" Returns the spent previous output."]
    #[must_use]
    pub const fn outpoint(&self) -> OutPoint {
        self.outpoint
    }

    #[doc = r" Returns the spent output's value and script."]
    #[must_use]
    pub const fn output(&self) -> &TxOut {
        &self.output
    }

    #[doc = r" Returns the identity of the source evidence."]
    #[must_use]
    pub const fn evidence(&self) -> &EvidenceRef {
        &self.evidence
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct SpentGroup {
    pub(super) candidates: BTreeMap<TxOut, BTreeSet<EvidenceRef>>,
}

impl SpentGroup {
    pub(super) fn observe(&mut self, record: &SpentOutputRecord) {
        self.candidates
            .entry(record.output.clone())
            .or_default()
            .insert(record.evidence.clone());
    }

    pub(super) fn evidence(&self) -> impl Iterator<Item = &EvidenceRef> {
        self.candidates.values().flatten()
    }
}

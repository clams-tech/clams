#![doc = r" Purpose assertions that every alias of one transaction must repeat."]

use super::super::TransactionObservationAudit;
use super::FundingObservationAgreement;
use bitcoin::OutPoint;
use clams_journal::bitcoin::{InputPurpose, OutputPurpose};
use std::collections::{BTreeMap, BTreeSet};

#[doc = r" Purpose assertions of the first alias, which every other alias must repeat."]
pub(super) struct PurposeSignatures {
    inputs: BTreeMap<OutPoint, BTreeSet<InputPurpose>>,
    outputs: BTreeMap<u32, BTreeSet<OutputPurpose>>,
}

impl PurposeSignatures {
    pub(super) fn of(observation: &TransactionObservationAudit) -> Self {
        Self {
            inputs: input_purpose_signature(observation),
            outputs: output_purpose_signature(observation),
        }
    }

    pub(super) fn check(
        &self,
        observation: &TransactionObservationAudit,
    ) -> Result<(), FundingObservationAgreement> {
        if input_purpose_signature(observation) != self.inputs {
            return Err(FundingObservationAgreement::ConflictingInputPurpose);
        }
        if output_purpose_signature(observation) != self.outputs {
            return Err(FundingObservationAgreement::ConflictingOutputPurpose);
        }
        Ok(())
    }
}

fn input_purpose_signature(
    observation: &TransactionObservationAudit,
) -> BTreeMap<OutPoint, BTreeSet<InputPurpose>> {
    let mut signature = BTreeMap::new();
    for claim in &observation.input_purposes {
        signature
            .entry(claim.previous_output())
            .or_insert_with(BTreeSet::new)
            .insert(claim.purpose());
    }
    signature
}

fn output_purpose_signature(
    observation: &TransactionObservationAudit,
) -> BTreeMap<u32, BTreeSet<OutputPurpose>> {
    let mut signature = BTreeMap::new();
    for claim in &observation.output_purposes {
        signature
            .entry(claim.vout())
            .or_insert_with(BTreeSet::new)
            .insert(claim.purpose());
    }
    signature
}

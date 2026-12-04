#![doc = "Binding of Bitcoin evidence to transaction inputs and outputs."]
use super::{
    BitcoinEvidenceSubject, BitcoinNormalizationError, BitcoinNormalizationIssue,
    BitcoinNormalizationRequest, OwnershipConflictTarget, ProvenanceBuilder, journal_ownership,
    prevout_issue,
};
use bitcoin::{OutPoint, Script, Txid};
use clams_bitcoin::{
    EvidenceRef, OwnershipIndex, OwnershipResolution, PrevoutError, PrevoutInventory,
};
use clams_journal::bitcoin::{
    InputPurpose, OutputEvidence, OutputPurpose, Ownership, PrevoutEvidence, is_proven_burn,
};
use std::collections::BTreeMap;

pub(super) struct EvidenceBinding {
    pub(super) provenance: ProvenanceBuilder,
    pub(super) issues: Vec<BitcoinNormalizationIssue>,
    pub(super) complete: bool,
}

impl EvidenceBinding {
    pub(super) fn inputs(
        &mut self,
        request: &BitcoinNormalizationRequest<'_>,
        ownership: &OwnershipIndex,
        prevouts: &PrevoutInventory<'_>,
        input_purposes: &BTreeMap<OutPoint, (InputPurpose, Vec<EvidenceRef>)>,
    ) -> Result<Vec<PrevoutEvidence>, BitcoinNormalizationError> {
        let mut bound_prevouts = Vec::with_capacity(request.transaction.input.len());
        let mut sorted_inputs = request
            .transaction
            .input
            .iter()
            .map(|input| input.previous_output)
            .collect::<Vec<_>>();
        sorted_inputs.sort_unstable();
        if !request.transaction.is_coinbase() {
            for previous_output in sorted_inputs {
                let (purpose, evidence) = input_purposes
                    .get(&previous_output)
                    .cloned()
                    .unwrap_or_else(|| (request.default_input_purpose, Vec::new()));
                self.provenance.push(
                    BitcoinEvidenceSubject::InputPurpose(previous_output),
                    evidence,
                )?;
                if purpose == InputPurpose::Unknown {
                    self.issues
                        .push(BitcoinNormalizationIssue::UnknownInputPurpose { previous_output });
                }

                let resolved = match prevouts.resolve(previous_output) {
                    Ok(resolved) => resolved,
                    Err(PrevoutError::MissingOutput { .. }) => {
                        if let Some(evidence) = self.unproven_prevout(
                            previous_output,
                            purpose,
                            ownership,
                            request.allocation,
                        )? {
                            bound_prevouts.push(evidence);
                        }
                        continue;
                    }
                    Err(error) => {
                        self.fail_prevout(previous_output, error)?;
                        continue;
                    }
                };
                self.provenance.push_canonical(
                    BitcoinEvidenceSubject::PreviousOutput(previous_output),
                    resolved.evidence(),
                )?;

                let Some(ownership_fact) = self.resolve_ownership(
                    previous_output,
                    &resolved.output().script_pubkey,
                    OwnershipConflictTarget::Input(previous_output),
                    ownership,
                )?
                else {
                    continue;
                };
                if ownership_fact == Ownership::Unknown {
                    self.issues
                        .push(BitcoinNormalizationIssue::UnknownOwnership {
                            target: OwnershipConflictTarget::Input(previous_output),
                        });
                }

                bound_prevouts.push(PrevoutEvidence::from_value(
                    previous_output,
                    resolved.output().value.to_sat(),
                    ownership_fact,
                    purpose,
                ));
            }
        }

        Ok(bound_prevouts)
    }
    pub(super) fn outputs(
        &mut self,
        request: &BitcoinNormalizationRequest<'_>,
        ownership: &OwnershipIndex,
        output_purposes: &BTreeMap<u32, (OutputPurpose, Vec<EvidenceRef>)>,
        txid: Txid,
    ) -> Result<Vec<OutputEvidence>, BitcoinNormalizationError> {
        let mut output_evidence = Vec::with_capacity(request.transaction.output.len());
        for (output, vout) in request.transaction.output.iter().zip(0u32..) {
            let outpoint = OutPoint::new(txid, vout);
            let proven_burn = is_proven_burn(&output.script_pubkey);
            let resolved_ownership = self.resolve_ownership(
                outpoint,
                &output.script_pubkey,
                OwnershipConflictTarget::Output(vout),
                ownership,
            )?;
            let ownership_fact = resolved_ownership.unwrap_or(Ownership::Unknown);
            if resolved_ownership.is_some() && ownership_fact == Ownership::Unknown && !proven_burn
            {
                self.issues
                    .push(BitcoinNormalizationIssue::UnknownOwnership {
                        target: OwnershipConflictTarget::Output(vout),
                    });
            }
            let (purpose, evidence) = output_purposes
                .get(&vout)
                .cloned()
                .unwrap_or_else(|| (request.default_output_purpose, Vec::new()));
            self.provenance
                .push(BitcoinEvidenceSubject::OutputPurpose(vout), evidence)?;
            if purpose == OutputPurpose::Unknown && !proven_burn {
                self.issues
                    .push(BitcoinNormalizationIssue::UnknownOutputPurpose { vout });
            }
            output_evidence.push(OutputEvidence::new(vout, ownership_fact, purpose));
        }

        Ok(output_evidence)
    }
    fn unproven_prevout(
        &mut self,
        previous_output: OutPoint,
        purpose: InputPurpose,
        ownership: &OwnershipIndex,
        allocation: Option<&super::AllocationClaim>,
    ) -> Result<Option<PrevoutEvidence>, BitcoinNormalizationError> {
        let Some(ownership_fact) = self.resolve_ownership(
            previous_output,
            Script::new(),
            OwnershipConflictTarget::Input(previous_output),
            ownership,
        )?
        else {
            return Ok(None);
        };
        if ownership_fact == Ownership::Unknown {
            self.fail_prevout(
                previous_output,
                PrevoutError::MissingOutput {
                    outpoint: previous_output,
                },
            )?;
            return Ok(None);
        }
        if ownership_fact == Ownership::OutsideScope
            && let Some(claim) = allocation
            && let Some(amount) = super::allocation::external_amount(claim, previous_output)
        {
            self.provenance.push(
                BitcoinEvidenceSubject::PreviousOutput(previous_output),
                allocation
                    .iter()
                    .map(|claim| claim.evidence.clone())
                    .collect(),
            )?;
            return Ok(Some(PrevoutEvidence::from_value(
                previous_output,
                amount,
                ownership_fact,
                purpose,
            )));
        }
        Ok(Some(PrevoutEvidence::unproven(
            previous_output,
            ownership_fact,
            purpose,
        )))
    }

    fn fail_prevout(
        &mut self,
        previous_output: OutPoint,
        error: PrevoutError,
    ) -> Result<(), BitcoinNormalizationError> {
        let (issue, evidence) = prevout_issue(error)?;
        self.provenance.push(
            BitcoinEvidenceSubject::PreviousOutput(previous_output),
            evidence,
        )?;
        self.issues.push(issue);
        self.complete = false;
        Ok(())
    }

    fn resolve_ownership(
        &mut self,
        outpoint: OutPoint,
        script: &Script,
        target: OwnershipConflictTarget,
        ownership: &OwnershipIndex,
    ) -> Result<Option<Ownership>, BitcoinNormalizationError> {
        let subject = match target {
            OwnershipConflictTarget::Input(outpoint) => {
                BitcoinEvidenceSubject::InputOwnership(outpoint)
            }
            OwnershipConflictTarget::Output(vout) => BitcoinEvidenceSubject::OutputOwnership(vout),
        };
        match ownership.resolve_shared(outpoint, script).as_ref() {
            OwnershipResolution::Resolved {
                ownership,
                evidence,
            } => {
                self.provenance.push_canonical(subject, evidence)?;
                Ok(Some(journal_ownership(*ownership)))
            }
            OwnershipResolution::Conflict { claims } => {
                self.provenance.push(
                    subject,
                    claims
                        .iter()
                        .map(|claim| claim.evidence().clone())
                        .collect(),
                )?;
                self.issues
                    .push(BitcoinNormalizationIssue::OwnershipConflict { target });
                self.complete = false;
                Ok(None)
            }
        }
    }
}

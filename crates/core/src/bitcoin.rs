#![doc = r" Composition from raw Bitcoin evidence into journal transaction observations."]

mod allocation;
pub mod processing;
pub use allocation::{AllocationClaim, policy_allocation};

use std::collections::BTreeSet;

use clams_bitcoin::{ChainConfirmation, OwnershipIndex, PrevoutInventory, ResolvedOwnership};
use clams_journal::bitcoin::{Confirmation, Ownership, OwnershipScope, TransactionObservation};

#[doc = r" Normalizes explicit wallet, previous-transaction, and purpose evidence."]
#[doc = r""]
#[doc = r" This pure bridge performs no I/O, chooses no active chain, and applies no"]
#[doc = r" journal account policy. A [`BitcoinNormalization::Bound`] value means amounts"]
#[doc = r" and shape are transaction-bound; its issues can still require journal review."]
#[doc = r" The transaction byte limit also bounds issue growth: normalization emits at"]
#[doc = r" most two issues per consensus input or output. Provenance amplification is"]
#[doc = r" bounded separately by [`BitcoinNormalizationLimits::max_evidence_refs`]."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`BitcoinNormalizationError`] for invalid claims, resource-limit"]
#[doc = r" violations, unmapped wallet evidence, or invalid transaction facts."]
pub fn normalize_bitcoin_transaction(
    request: BitcoinNormalizationRequest<'_>,
    ownership: &OwnershipIndex,
    prevouts: &PrevoutInventory<'_>,
    limits: BitcoinNormalizationLimits,
) -> Result<BitcoinNormalization, BitcoinNormalizationError> {
    if ownership.network() != prevouts.network() {
        return Err(BitcoinNormalizationError::OwnershipNetworkMismatch {
            ownership: ownership.network(),
            inventory: prevouts.network(),
        });
    }
    validate_initial_bounds(&request, limits)?;
    let allocation = request.allocation;

    let source = ownership
        .sources()
        .wallet_for(request.observed.source())
        .ok_or_else(|| BitcoinNormalizationError::UnmappedObservationSource {
            observer: request.observed.source().clone(),
        })?;
    let input_targets = request
        .transaction
        .input
        .iter()
        .map(|input| input.previous_output)
        .collect::<BTreeSet<_>>();
    let output_count = request.transaction.output.len();
    validate_purpose_targets(&request, &input_targets, output_count)?;
    let mut purpose_evidence_refs = 0;
    let input_purposes = merge_input_purposes(
        request.input_purposes,
        &mut purpose_evidence_refs,
        limits.evidence_refs,
    )?;
    let output_purposes = merge_output_purposes(
        request.output_purposes,
        &mut purpose_evidence_refs,
        limits.evidence_refs,
    )?;

    let txid = request.transaction.compute_txid();
    let mut provenance = ProvenanceBuilder::new(limits.evidence_refs);
    provenance.push(
        BitcoinEvidenceSubject::Transaction,
        std::iter::once(request.observed.clone())
            .chain(
                request
                    .allocation
                    .iter()
                    .map(|claim| claim.evidence.clone()),
            )
            .collect(),
    )?;

    let mut binding = EvidenceBinding {
        provenance,
        issues: Vec::new(),
        complete: true,
    };
    let bound_prevouts = binding.inputs(&request, ownership, prevouts, &input_purposes)?;
    let output_evidence = binding.outputs(&request, ownership, &output_purposes, txid)?;
    let EvidenceBinding {
        provenance,
        issues,
        complete,
    } = binding;

    let provenance = provenance.finish();
    if !complete {
        return Ok(BitcoinNormalization::Incomplete {
            txid,
            provenance,
            issues,
        });
    }

    let scope = OwnershipScope::try_new(ownership.sources().wallets().to_vec())
        .map_err(|source| BitcoinNormalizationError::InvalidTransactionFacts { txid, source })?;
    let observation = TransactionObservation::from_transaction(
        source,
        prevouts.network(),
        request.transaction,
        request.confirmation.map(journal_confirmation),
        scope,
        clams_journal::bitcoin::TransactionEvidence {
            prevouts: bound_prevouts,
            outputs: output_evidence,
            allocation: allocation
                .map(|claim| policy_allocation(&claim.value, txid))
                .transpose()?,
        },
    )
    .map_err(|source| BitcoinNormalizationError::InvalidTransactionFacts { txid, source })?;
    Ok(BitcoinNormalization::Bound {
        observation: Box::new(observation),
        provenance,
        issues,
    })
}

const fn journal_ownership(ownership: ResolvedOwnership) -> Ownership {
    match ownership {
        ResolvedOwnership::Owned(wallet) => Ownership::Owned(wallet),
        ResolvedOwnership::OutsideScope => Ownership::OutsideScope,
        ResolvedOwnership::Unknown => Ownership::Unknown,
    }
}

const fn journal_confirmation(confirmation: ChainConfirmation) -> Confirmation {
    Confirmation::new(
        confirmation.block_hash(),
        confirmation.height(),
        confirmation.timestamp(),
    )
}


mod claims;
pub use claims::{
    BitcoinNormalizationLimits, BitcoinNormalizationRequest, InputPurposeClaim, OutputPurposeClaim,
};
mod provenance;
use provenance::ProvenanceBuilder;
pub use provenance::{BitcoinEvidenceSubject, BitcoinEvidenceUse, BitcoinNormalizationProvenance};
mod outcomes;
pub use outcomes::{
    BitcoinNormalization, BitcoinNormalizationError, BitcoinNormalizationIssue,
    OwnershipConflictTarget, PurposeConflictTarget,
};
mod purpose;
use purpose::{
    merge_input_purposes, merge_output_purposes, validate_initial_bounds, validate_purpose_targets,
};
mod lookup;
pub(crate) use lookup::output_at;
mod origin;
pub(crate) use origin::{funding_channel_id, transaction_origin};
mod prevout;
use prevout::prevout_issue;

mod binding;
use binding::EvidenceBinding;

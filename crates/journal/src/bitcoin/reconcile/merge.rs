#![doc = "Merging of Bitcoin observations into a resolved transaction."]
use super::{
    BTreeSet, InputFact, InputPurpose, OutputFact, OutputPurpose, Ownership, OwnershipScope,
    ReconcileError, ResolvedBitcoinTransaction, TransactionObservation, TransactionProvenance,
    one_value, optional_one_value, validate_allocation, validate_inputs, validate_outputs,
};

#[doc = r" Reconciles observations of one transaction without I/O."]
#[doc = r""]
#[doc = r" Observations of one transaction describe the same consensus data, so the merge"]
#[doc = r" never fails on a source's disagreement. The smallest network, transaction ID and"]
#[doc = r" known amount win, the latest confirmation wins, and a specialized purpose beats an"]
#[doc = r" ordinary one. Ownership is a union: an owning connection beats `OutsideScope`, and when"]
#[doc = r" several connections own one value the smallest connection ID holds it, so the value"]
#[doc = r" is never counted twice."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`ReconcileError`] for empty input, an invalid merged fact set, or a"]
#[doc = r" provenance, ownership-scope, shape or allocation difference."]
pub fn reconcile_observations(
    observations: &[TransactionObservation],
) -> Result<ResolvedBitcoinTransaction, ReconcileError> {
    let Some(first) = observations.first() else {
        return Err(ReconcileError::EmptyObservations);
    };
    let network = observations
        .iter()
        .map(TransactionObservation::network)
        .min()
        .ok_or(ReconcileError::EmptyObservations)?;
    let txid = observations
        .iter()
        .map(TransactionObservation::txid)
        .min()
        .ok_or(ReconcileError::EmptyObservations)?;
    let confirmation = observations
        .iter()
        .filter_map(|observation| observation.confirmation().copied())
        .max_by_key(|confirmation| (confirmation.height(), *confirmation));
    let provenance = reconcile_provenance(observations)?;
    let ownership_scope = reconcile_scope(observations)?;
    validate_shapes(first, observations)?;
    let inputs = reconcile_inputs(first, observations)?;
    let outputs = reconcile_outputs(first, observations)?;
    validate_inputs(&inputs)?;
    validate_outputs(&outputs)?;
    let allocation = optional_one_value(
        observations
            .iter()
            .filter_map(|observation| observation.allocation().cloned()),
        |_, _| ReconcileError::AllocationConflict,
    )?;
    if let Some(allocation) = &allocation {
        validate_allocation(
            &inputs,
            &outputs,
            provenance.coinbase_disposition(),
            &ownership_scope,
            allocation,
        )?;
    }
    let sources = observations
        .iter()
        .map(TransactionObservation::source)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(ResolvedBitcoinTransaction {
        network,
        txid,
        confirmation,
        inputs,
        outputs,
        sources,
        ownership_scope,
        allocation,
        provenance,
    })
}
pub(super) fn reconcile_provenance(
    observations: &[TransactionObservation],
) -> Result<TransactionProvenance, ReconcileError> {
    one_value(
        observations.iter().map(TransactionObservation::provenance),
        || ReconcileError::EmptyObservations,
        |_, _| ReconcileError::ProvenanceConflict,
    )
}
pub(super) fn reconcile_scope(
    observations: &[TransactionObservation],
) -> Result<OwnershipScope, ReconcileError> {
    one_value(
        observations
            .iter()
            .map(|observation| observation.ownership_scope().clone()),
        || ReconcileError::EmptyObservations,
        |_, _| ReconcileError::OwnershipScopeConflict,
    )
}
pub(super) fn validate_shapes(
    first: &TransactionObservation,
    observations: &[TransactionObservation],
) -> Result<(), ReconcileError> {
    if !observations.iter().all(|observation| {
        observation.inputs().len() == first.inputs().len()
            && observation
                .inputs()
                .iter()
                .zip(first.inputs())
                .all(|(left, right)| left.previous_output() == right.previous_output())
    }) {
        return Err(ReconcileError::InputShapeConflict);
    }
    if !observations.iter().all(|observation| {
        observation.outputs().len() == first.outputs().len()
            && observation
                .outputs()
                .iter()
                .zip(first.outputs())
                .all(|(left, right)| left.vout() == right.vout())
    }) {
        return Err(ReconcileError::OutputShapeConflict);
    }
    Ok(())
}
pub(super) fn reconcile_inputs(
    first: &TransactionObservation,
    observations: &[TransactionObservation],
) -> Result<Vec<InputFact>, ReconcileError> {
    let mut reconciled = Vec::with_capacity(first.inputs().len());
    for index in 0..first.inputs().len() {
        let observed = observed_at(observations, index, TransactionObservation::inputs)
            .ok_or(ReconcileError::InputShapeConflict)?;
        let Some(input) = observed.first() else {
            return Err(ReconcileError::InputShapeConflict);
        };
        reconciled.push(InputFact::with_evidence(
            input.previous_output(),
            observed.iter().filter_map(|fact| fact.amount_sats()).min(),
            merged_ownership(observed.iter().map(|fact| fact.ownership())),
            merged_purpose(
                observed.iter().map(|fact| fact.purpose()),
                InputPurpose::Unknown,
            ),
        ));
    }
    Ok(reconciled)
}
pub(super) fn reconcile_outputs(
    first: &TransactionObservation,
    observations: &[TransactionObservation],
) -> Result<Vec<OutputFact>, ReconcileError> {
    let mut reconciled = Vec::with_capacity(first.outputs().len());
    for index in 0..first.outputs().len() {
        let observed = observed_at(observations, index, TransactionObservation::outputs)
            .ok_or(ReconcileError::OutputShapeConflict)?;
        let Some(output) = observed.first() else {
            return Err(ReconcileError::OutputShapeConflict);
        };
        reconciled.push(OutputFact::with_purpose(
            output.vout(),
            observed
                .iter()
                .map(|fact| fact.amount_sats())
                .min()
                .unwrap_or_else(|| output.amount_sats()),
            merged_ownership(observed.iter().map(|fact| fact.ownership())),
            merged_purpose(
                observed.iter().map(|fact| fact.purpose()),
                OutputPurpose::Unknown,
            ),
        ));
    }
    Ok(reconciled)
}

fn observed_at<T>(
    observations: &[TransactionObservation],
    index: usize,
    facts_of: fn(&TransactionObservation) -> &[T],
) -> Option<Vec<&T>> {
    observations
        .iter()
        .map(|observation| facts_of(observation).get(index))
        .collect()
}

fn merged_ownership(ownerships: impl Iterator<Item = Ownership>) -> Ownership {
    ownerships.fold(Ownership::Unknown, |merged, ownership| {
        match (merged, ownership) {
            (Ownership::Owned(left), Ownership::Owned(right)) => Ownership::Owned(left.min(right)),
            (owned @ Ownership::Owned(_), _) | (_, owned @ Ownership::Owned(_)) => owned,
            (Ownership::Unknown, other) | (other, Ownership::Unknown) => other,
            (Ownership::OutsideScope, Ownership::OutsideScope) => Ownership::OutsideScope,
        }
    })
}

fn merged_purpose<P: Ord + Copy>(purposes: impl Iterator<Item = P>, unknown: P) -> P {
    purposes
        .filter(|purpose| *purpose != unknown)
        .max()
        .unwrap_or(unknown)
}

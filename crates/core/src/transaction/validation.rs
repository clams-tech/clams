#![doc = "Validation that the evidence identities of a transaction's observations, spend candidates and native records are consistent, and that its purposes fit."]
use super::{
    ChannelIndexCoverage, DecodedChannel, PreparedTransactionEvidence, RoutingInputs,
    TransactionObservationAudit, TransactionProcessingLimits, TransactionRequest,
    TransactionReview,
};
use crate::bitcoin::processing::{BitcoinSpendEvidence, InputSpendSet};
use bitcoin::{Transaction, Txid};
use clams_bitcoin::{ChainConfirmation, EvidenceRef};
use clams_journal::bitcoin::{InputPurpose, OutputPurpose};
use purposes::PurposeSignatures;
use std::collections::BTreeMap;

mod purposes;

#[doc = r" One immutable source identity participating in transaction preparation."]
#[doc = r" Native records have no transaction ID and therefore cannot share an"]
#[doc = r" identity with a transaction observation or spend candidate."]
#[derive(Clone, Copy)]
pub(super) struct EvidenceIdentity<'a> {
    pub(super) observed: &'a EvidenceRef,
    pub(super) txid: Option<Txid>,
    pub(super) transaction: Option<&'a Transaction>,
    pub(super) confirmation: Option<ChainConfirmation>,
}

impl<'a> EvidenceIdentity<'a> {
    #[doc = r" The identity of one retained transaction observation."]
    pub(super) fn observation(observation: &'a TransactionObservationAudit) -> Self {
        Self {
            observed: &observation.observed,
            txid: Some(observation.transaction.compute_txid()),
            transaction: Some(&observation.transaction),
            confirmation: observation.confirmation,
        }
    }
}

#[doc = r" Identities of every spend candidate, then of every native channel record."]
pub(super) fn spend_and_native_identities<'a>(
    spends: &'a BitcoinSpendEvidence,
    channels: impl Iterator<Item = &'a EvidenceRef> + 'a,
) -> impl Iterator<Item = EvidenceIdentity<'a>> {
    spends
        .sets()
        .iter()
        .flat_map(InputSpendSet::candidates)
        .map(|candidate| EvidenceIdentity {
            observed: candidate.evidence(),
            txid: Some(candidate.txid()),
            transaction: None,
            confirmation: None,
        })
        .chain(channels.map(|observed| EvidenceIdentity {
            observed,
            txid: None,
            transaction: None,
            confirmation: None,
        }))
}

#[doc = r" Identities of all retained observations, spends and native records of one preparation."]
pub(super) fn prepared_identities(
    input: &PreparedTransactionEvidence,
) -> impl Iterator<Item = EvidenceIdentity<'_>> {
    input
        .observations
        .iter()
        .chain(&input.previous)
        .map(EvidenceIdentity::observation)
        .chain(spend_and_native_identities(
            &input.spends,
            input.channels.iter().map(|channel| &channel.observed),
        ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EvidenceIdentityError {
    LimitExceeded,
    Reused(EvidenceRef),
}

#[doc = r" Checks cross-role source identities after caller bounds have limited the"]
#[doc = r" retained input. A candidate referring to the current transaction is valid;"]
#[doc = r" every other transaction-ID contradiction and every native cross-role reuse"]
#[doc = r" remains rejected."]
pub(super) fn validate_evidence_identities<'a>(
    identities: impl Iterator<Item = EvidenceIdentity<'a>>,
    maximum: usize,
) -> Result<(), EvidenceIdentityError> {
    let identities = identities.collect::<Vec<_>>();
    if maximum == 0 || identities.len() > maximum {
        return Err(EvidenceIdentityError::LimitExceeded);
    }
    let mut seen = BTreeMap::<EvidenceRef, EvidenceIdentityFact<'a>>::new();
    for identity in identities {
        if let Some(previous) = seen.get(identity.observed).copied() {
            if !compatible_identity(previous, identity) {
                return Err(EvidenceIdentityError::Reused(identity.observed.clone()));
            }
        } else {
            seen.insert(
                identity.observed.clone(),
                EvidenceIdentityFact::from(identity),
            );
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct EvidenceIdentityFact<'a> {
    txid: Option<Txid>,
    transaction: Option<&'a Transaction>,
    confirmation: Option<ChainConfirmation>,
}

impl<'a> From<EvidenceIdentity<'a>> for EvidenceIdentityFact<'a> {
    fn from(identity: EvidenceIdentity<'a>) -> Self {
        Self {
            txid: identity.txid,
            transaction: identity.transaction,
            confirmation: identity.confirmation,
        }
    }
}

fn compatible_identity(previous: EvidenceIdentityFact<'_>, current: EvidenceIdentity<'_>) -> bool {
    match (previous.txid, current.txid) {
        (None, None) => true,
        (Some(previous_txid), Some(current_txid)) if previous_txid == current_txid => {
            match (previous.transaction, current.transaction) {
                (Some(previous_transaction), Some(current_transaction)) => {
                    previous_transaction == current_transaction
                        && previous.confirmation == current.confirmation
                }
                _ => true,
            }
        }
        _ => false,
    }
}

#[doc = r" Agreement failures for the funding adapter's all-observation validation."]
#[doc = r" These checks are deliberately separate from routing reviews: funding must"]
#[doc = r" not inherit the ordinary router's decision to reserve every channel"]
#[doc = r" candidate for review."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(super) enum FundingObservationAgreement {
    #[doc = r" No transaction observations were retained."]
    #[error("no transaction observations were retained")]
    Empty,
    #[doc = r" A source alias is outside the immutable processing scope."]
    #[error("observation source is outside the processing scope")]
    UnmappedSource,
    #[doc = r" An observation names a different transaction ID."]
    #[error("observation names a different transaction id")]
    DifferentTransaction,
    #[doc = r" Observations disagree in full consensus bytes, including witnesses."]
    #[error("observations disagree in transaction bytes")]
    DifferentTransactionBytes,
    #[doc = r" One source withdrew or changed the active-chain confirmation assertion."]
    #[error("observations conflict on confirmation")]
    ConflictingConfirmation,
    #[doc = r" Input-purpose assertions differ across aliases."]
    #[error("observations conflict on input purposes")]
    ConflictingInputPurpose,
    #[doc = r" Output-purpose assertions differ across aliases."]
    #[error("observations conflict on output purposes")]
    ConflictingOutputPurpose,
    #[doc = r" A source evidence identity was reused for two submitted observations."]
    #[error("evidence identity is reused for two observations")]
    ReusedEvidence,
    #[doc = r" The application selected the same source identity more than once."]
    #[error("selected evidence identity is ambiguous")]
    AmbiguousSelected,
}

#[doc = r" Validates every retained transaction observation before an adapter selects"]
#[doc = r" its exact source reference. Aliases may use different evidence references,"]
#[doc = r" but all transaction, confirmation and purpose facts must agree."]
pub(super) fn validate_funding_observations(
    input: &PreparedTransactionEvidence,
    selected: &EvidenceRef,
) -> Result<(), FundingObservationAgreement> {
    validate_observation_group(input, &input.observations, selected, input.txid, true, true)
}

#[doc = r" Validates one complete alias group before a specialized adapter selects a"]
#[doc = r" retained observation. Parent transactions may be supplied by independent"]
#[doc = r" chain sources, so callers can disable source-wallet membership while still"]
#[doc = r" requiring exact transaction and confirmation agreement. Parent-purpose"]
#[doc = r" arrays remain caller archive facts unless `compare_purposes` is enabled."]
pub(super) fn validate_observation_group(
    input: &PreparedTransactionEvidence,
    observations: &[TransactionObservationAudit],
    selected: &EvidenceRef,
    expected_txid: Txid,
    require_mapped_source: bool,
    compare_purposes: bool,
) -> Result<(), FundingObservationAgreement> {
    let Some(first) = observations.first() else {
        return Err(FundingObservationAgreement::Empty);
    };
    let signatures = compare_purposes.then(|| PurposeSignatures::of(first));
    let mut evidence = BTreeMap::new();
    for observation in observations {
        if let Some(previous) = evidence.insert(observation.observed.clone(), observation) {
            return Err(reused_evidence(
                previous,
                observation,
                signatures.as_ref(),
                selected,
            ));
        }
        if require_mapped_source
            && input
                .scope
                .sources()
                .wallet_for(observation.observed.source())
                .is_none()
        {
            return Err(FundingObservationAgreement::UnmappedSource);
        }
        if observation.transaction.compute_txid() != expected_txid {
            return Err(FundingObservationAgreement::DifferentTransaction);
        }
        if observation.transaction != first.transaction {
            return Err(FundingObservationAgreement::DifferentTransactionBytes);
        }
        if observation.confirmation != first.confirmation {
            return Err(FundingObservationAgreement::ConflictingConfirmation);
        }
        if let Some(signatures) = &signatures {
            signatures.check(observation)?;
        }
    }
    Ok(())
}

#[doc = r" Classifies an evidence identity submitted twice: an identical repeat of the"]
#[doc = r" selected identity is ambiguous, and every other repeat is reuse."]
fn reused_evidence(
    previous: &TransactionObservationAudit,
    observation: &TransactionObservationAudit,
    signatures: Option<&PurposeSignatures>,
    selected: &EvidenceRef,
) -> FundingObservationAgreement {
    let same_facts = previous.transaction == observation.transaction
        && previous.confirmation == observation.confirmation
        && signatures.is_none_or(|signatures| signatures.check(previous).is_ok());
    if same_facts && observation.observed == *selected {
        FundingObservationAgreement::AmbiguousSelected
    } else {
        FundingObservationAgreement::ReusedEvidence
    }
}

pub(super) fn validate_group(
    request: &TransactionRequest<'_>,
    reviews: &mut Vec<TransactionReview>,
) {
    let (ChannelIndexCoverage::Complete {
        scope: index_scope, ..
    }
    | ChannelIndexCoverage::Incomplete {
        scope: index_scope, ..
    }) = &request.channel_index;
    if request.ownership.network() != request.scope.network()
        || request.prevouts.network() != request.scope.network()
        || request.spends.network() != request.scope.network()
        || request.spends.snapshot() != request.scope.snapshot()
        || request.ownership.sources() != request.scope.sources()
        || index_scope != request.scope
    {
        reviews.push(TransactionReview::ScopeMismatch);
    }
    let Some(first) = request.observations.first() else {
        reviews.push(TransactionReview::EmptyGroup);
        return;
    };
    for observation in request.observations {
        check_source(request, observation.observed(), reviews);
        if observation.transaction().compute_txid() != request.txid {
            reviews.push(TransactionReview::DifferentTransaction(
                observation.observed().clone(),
            ));
        }
        if observation.transaction() != first.transaction() {
            reviews.push(TransactionReview::DifferentTransactionBytes);
        }
        for claim in observation.input_purposes() {
            if let InputPurpose::Specialized(purpose) = claim.purpose() {
                reviews.push(TransactionReview::SpecializedPurpose(purpose));
            }
        }
        for claim in observation.output_purposes() {
            if let OutputPurpose::Specialized(purpose) = claim.purpose() {
                reviews.push(TransactionReview::SpecializedPurpose(purpose));
            }
        }
    }
}

pub(super) fn check_source(
    request: &TransactionRequest<'_>,
    observed: &EvidenceRef,
    reviews: &mut Vec<TransactionReview>,
) {
    if request
        .scope
        .sources()
        .wallet_for(observed.source())
        .is_none()
    {
        reviews.push(TransactionReview::UnmappedSource(observed.clone()));
    }
}

pub(super) fn validate_aliases(
    request: &TransactionRequest<'_>,
    inputs: &RoutingInputs,
    limits: TransactionProcessingLimits,
    reviews: &mut Vec<TransactionReview>,
) {
    let identities = request
        .observations
        .iter()
        .map(|observation| EvidenceIdentity {
            observed: observation.observed(),
            txid: Some(observation.transaction().compute_txid()),
            transaction: Some(observation.transaction()),
            confirmation: observation.confirmation(),
        })
        .chain(inputs.prevouts.iter().map(EvidenceIdentity::observation))
        .chain(spend_and_native_identities(
            request.spends,
            inputs.channels.iter().map(|channel| &channel.observed),
        ));
    if let Err(error) = validate_evidence_identities(identities, limits.bitcoin.max_evidence_refs())
    {
        reviews.push(match error {
            EvidenceIdentityError::LimitExceeded => TransactionReview::LimitExceeded {
                limit: "evidence_refs",
                maximum: limits.bitcoin.max_evidence_refs(),
            },
            EvidenceIdentityError::Reused(observed) => TransactionReview::ReusedEvidence(observed),
        });
    }
    let mut observations = BTreeMap::new();
    for observation in request.observations {
        if observations
            .insert(observation.observed(), observation)
            .is_some_and(|prior| prior != observation)
        {
            reviews.push(TransactionReview::ReusedEvidence(
                observation.observed().clone(),
            ));
        }
    }
    let mut raw = BTreeMap::new();

    for observation in inputs.observations.iter().chain(&inputs.prevouts) {
        if raw
            .insert(&observation.observed, observation)
            .is_some_and(|prior| {
                prior.transaction != observation.transaction
                    || prior.confirmation != observation.confirmation
            })
        {
            reviews.push(TransactionReview::ReusedEvidence(
                observation.observed.clone(),
            ));
        }
    }
    let mut native = BTreeMap::<&EvidenceRef, &DecodedChannel>::new();
    for channel in &inputs.channels {
        if native
            .insert(&channel.observed, channel)
            .is_some_and(|prior| prior != channel)
        {
            reviews.push(TransactionReview::ReusedEvidence(channel.observed.clone()));
        }
    }
}

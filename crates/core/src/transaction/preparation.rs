#![doc = r" Bounded owned transaction evidence assembled by an external index."]
use super::{
    ChannelIndexCoverage, NativeChannelObservation, TransactionDisposition,
    TransactionObservationAudit, TransactionProcessingLimits, TransactionRequest,
    TransactionRouteDisposition, prepare_transaction_route,
};
use crate::bitcoin::{
    BitcoinNormalizationRequest,
    processing::{BitcoinProcessingScope, BitcoinSpendEvidence},
};
use bitcoin::{Network, OutPoint, TxOut, Txid};
use clams_bitcoin::{
    EvidenceRef, InventoryError, InventoryLimits, OwnershipClaim, OwnershipError, OwnershipIndex,
    OwnershipLimits, PrevoutInventory, SpentOutputRecord, TransactionRecord,
};
use clams_journal::rules::AccountRules;
use clams_ledger::AssetId;
use clams_source::{OriginalPayload, routing::ChannelRecordKind};

#[doc = r" Bounded indexes and transaction observations shared by ordinary and funding"]
#[doc = r" preparation. The indexes borrow only from the caller's retained evidence."]
pub(super) struct PreparedTransactionIndexes<'a> {
    pub(super) ownership: OwnershipIndex,
    pub(super) previous: PrevoutInventory<'a>,
}

#[doc = r" An owned original channel object ready for bounded routing."]
#[derive(Clone)]
pub struct PreparedChannelEvidence {
    #[doc = r" Explicit network attribution."]
    pub network: Network,
    #[doc = r" Immutable original identity."]
    pub observed: EvidenceRef,
    #[doc = r" Native response shape."]
    pub kind: ChannelRecordKind,
    #[doc = r" Unmodified source payload, including malformed metadata."]
    pub payload: OriginalPayload,
}

#[doc = r" One externally grouped transaction and all bounded supporting domain evidence."]
#[doc = r""]
#[doc = r" No ownership, purpose, active-chain inclusion, or completeness is inferred."]
#[doc = r" The caller retains the complete original archive before creating this value."]
pub struct PreparedTransactionEvidence {
    #[doc = "Explicit user allocation from the issue owner's connection policy."]
    pub allocation: Option<crate::bitcoin::AllocationClaim>,
    #[doc = r" Immutable network, source aliases, snapshot and requested interval."]
    pub scope: BitcoinProcessingScope,
    #[doc = r" Exact group identity."]
    pub txid: Txid,
    #[doc = r" Every observation and alias of this transaction."]
    pub observations: Vec<TransactionObservationAudit>,
    #[doc = r" Every available parent observation, retaining conflicting witnesses."]
    pub previous: Vec<TransactionObservationAudit>,
    #[doc = r" Every source-reported output spent by this group's transactions."]
    pub spent: Vec<SpentOutputRecord>,
    #[doc = r" Explicit claims from every relevant source alias."]
    pub ownership: Vec<OwnershipClaim>,
    #[doc = r" Original coverage assertions plus all indexed competing candidates."]
    pub spends: BitcoinSpendEvidence,
    #[doc = r" All relevant original native channel objects."]
    pub channels: Vec<PreparedChannelEvidence>,
    #[doc = r" Caller-established historical candidate coverage."]
    pub channel_index: ChannelIndexCoverage,
    #[doc = r" Durable complete-input archive identity."]
    pub archive: EvidenceRef,
}

impl PreparedTransactionEvidence {
    #[doc = r" Every retained report of the output at `outpoint`: one per retained"]
    #[doc = r" observation of its full creating transaction, then one per"]
    #[doc = r" source-reported spent output, in retention order."]
    pub fn previous_outputs(&self, outpoint: OutPoint) -> impl Iterator<Item = &TxOut> + '_ {
        self.previous
            .iter()
            .filter(move |parent| parent.transaction.compute_txid() == outpoint.txid)
            .filter_map(move |parent| crate::bitcoin::output_at(&parent.transaction, outpoint.vout))
            .chain(
                self.spent
                    .iter()
                    .filter(move |record| record.outpoint() == outpoint)
                    .map(SpentOutputRecord::output),
            )
    }
}

#[doc = r" Independent bounds for owned evidence indexing and transaction routing."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default)]
pub struct TransactionPreparationLimits {
    #[doc = r" Ownership source, claim and script bounds."]
    pub ownership: OwnershipLimits,
    #[doc = r" Full previous-transaction index bounds."]
    pub inventory: InventoryLimits,
    #[doc = r" Existing routing and ordinary accounting bounds."]
    pub processing: TransactionProcessingLimits,
    #[doc = r" When true, unmatched scripts and outpoints are outside the owned wallet."]
    pub unknown_ownership_unowned: bool,
    #[doc = r" When true, inputs and outputs without a purpose claim are ordinary."]
    pub unknown_purpose_ordinary: bool,
    #[doc = r" When true, indexed archive spends are a complete candidate set."]
    pub observed_spends_complete: bool,
}

impl TransactionPreparationLimits {
    #[doc = r" Creates default transaction preparation limits."]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[doc = r" Overrides ownership index bounds."]
    #[must_use]
    pub const fn with_ownership(mut self, ownership: OwnershipLimits) -> Self {
        self.ownership = ownership;
        self
    }

    #[doc = r" Overrides previous-transaction inventory bounds."]
    #[must_use]
    pub const fn with_inventory(mut self, inventory: InventoryLimits) -> Self {
        self.inventory = inventory;
        self
    }

    #[doc = r" Overrides routing and ordinary transaction processing bounds."]
    #[must_use]
    pub const fn with_processing(mut self, processing: TransactionProcessingLimits) -> Self {
        self.processing = processing;
        self
    }

    #[doc = r" Sets whether unmatched scripts and outpoints count as unowned."]
    #[must_use]
    pub const fn with_unknown_ownership_unowned(mut self, value: bool) -> Self {
        self.unknown_ownership_unowned = value;
        self
    }

    #[doc = r" Sets whether inputs and outputs without purpose claims default to ordinary."]
    #[must_use]
    pub const fn with_unknown_purpose_ordinary(mut self, value: bool) -> Self {
        self.unknown_purpose_ordinary = value;
        self
    }

    #[doc = r" Sets whether indexed archive spends form a complete candidate set."]
    #[must_use]
    pub const fn with_observed_spends_complete(mut self, value: bool) -> Self {
        self.observed_spends_complete = value;
        self
    }
}
#[doc = r" Preparation failure; original input remains in the caller's retained archive."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum TransactionPreparationError {
    #[doc = r" Explicit ownership claims could not form a valid bounded index."]
    #[error("invalid transaction ownership: {0}")]
    Ownership(#[from] OwnershipError),
    #[doc = r" Full previous-transaction evidence could not form a bounded index."]
    #[error("invalid previous transaction evidence: {0}")]
    Inventory(#[from] InventoryError),
    #[doc = r" A construction bound failed before cloning evidence."]
    #[error("transaction preparation exceeds {0}")]
    LimitExceeded(&'static str),
}

#[doc = r" Constructs bounded indexes and delegates exactly once to the transaction router."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns invalid ownership/inventory or resource-limit errors. The caller must"]
#[doc = r" persist these failures alongside the original archive, without partial posting."]
pub fn prepare_transaction(
    input: &PreparedTransactionEvidence,
    asset: AssetId,
    rules: &AccountRules,
    limits: TransactionPreparationLimits,
) -> Result<TransactionDisposition, TransactionPreparationError> {
    Ok(prepare_prepared_transaction(input, asset, limits)?.apply(rules))
}

pub(super) fn prepare_prepared_transaction(
    input: &PreparedTransactionEvidence,
    asset: AssetId,
    limits: TransactionPreparationLimits,
) -> Result<TransactionRouteDisposition, TransactionPreparationError> {
    let prepared = prepare_indexes(input, limits)?;
    let observations = normalize_observations(input, limits.unknown_purpose_ordinary);
    let channels = input
        .channels
        .iter()
        .map(|record| NativeChannelObservation {
            network: record.network,
            observed: &record.observed,
            kind: record.kind,
            payload: &record.payload,
        })
        .collect::<Vec<_>>();
    Ok(prepare_transaction_route(
        &TransactionRequest {
            scope: &input.scope,
            txid: input.txid,
            observations: &observations,
            ownership: &prepared.ownership,
            prevouts: &prepared.previous,
            spends: &input.spends,
            channels: &channels,
            channel_index: input.channel_index.clone(),
        },
        asset,
        limits.processing,
    ))
}

#[doc = r" Builds the bounded transaction-local indexes without selecting an"]
#[doc = r" accounting route. Funding preparation uses this same construction so its"]
#[doc = r" ownership and previous-transaction authority cannot drift from ordinary"]
#[doc = r" preparation."]
pub(super) fn prepare_indexes(
    input: &PreparedTransactionEvidence,
    limits: TransactionPreparationLimits,
) -> Result<PreparedTransactionIndexes<'_>, TransactionPreparationError> {
    check_bounds(input, limits)?;
    let ownership = OwnershipIndex::try_new(
        input.scope.network(),
        input.scope.sources().clone(),
        input.ownership.clone(),
        limits.ownership,
    )?;
    let ownership = if limits.unknown_ownership_unowned {
        ownership.treat_missing_as_unowned()
    } else {
        ownership
    };
    let previous = input
        .previous
        .iter()
        .map(|record| {
            TransactionRecord::new(
                &record.transaction,
                record.observed.clone(),
                record.confirmation,
            )
        })
        .collect();
    let previous = PrevoutInventory::try_new(
        input.scope.network(),
        previous,
        input.spent.clone(),
        limits.inventory,
    )?;
    Ok(PreparedTransactionIndexes {
        ownership,
        previous,
    })
}

fn normalize_observations(
    input: &PreparedTransactionEvidence,
    ordinary_purpose: bool,
) -> Vec<BitcoinNormalizationRequest<'_>> {
    input
        .observations
        .iter()
        .map(|record| {
            let request = BitcoinNormalizationRequest::new(
                &record.transaction,
                &record.observed,
                record.confirmation,
                &record.input_purposes,
                &record.output_purposes,
            )
            .with_allocation(input.allocation.as_ref());
            if ordinary_purpose {
                request.with_ordinary_purpose_defaults()
            } else {
                request
            }
        })
        .collect()
}

fn check_bounds(
    input: &PreparedTransactionEvidence,
    limits: TransactionPreparationLimits,
) -> Result<(), TransactionPreparationError> {
    for (actual, maximum, name) in [
        (
            input.previous.len().saturating_add(input.spent.len()),
            limits.inventory.max_records(),
            "previous records",
        ),
        (
            input.observations.len(),
            limits.processing.bitcoin.max_observations(),
            "observations",
        ),
        (
            input.channels.len(),
            limits.processing.max_native_records,
            "channel records",
        ),
    ] {
        if maximum == 0 || actual > maximum {
            return Err(TransactionPreparationError::LimitExceeded(name));
        }
    }
    let spend_sets = limits.processing.bitcoin.spends();
    if spend_sets.max_input_sets() == 0 || input.spends.sets().len() > spend_sets.max_input_sets() {
        return Err(TransactionPreparationError::LimitExceeded("spend sets"));
    }
    let candidates = input.spends.sets().iter().try_fold(0usize, |total, set| {
        total.checked_add(set.candidates().len())
    });
    if spend_sets.max_candidates() == 0
        || candidates.is_none_or(|count| count > spend_sets.max_candidates())
    {
        return Err(TransactionPreparationError::LimitExceeded(
            "spend candidates",
        ));
    }
    if input.ownership.len() > limits.ownership.max_claims() {
        return Err(TransactionPreparationError::LimitExceeded(
            "ownership claims",
        ));
    }
    let purpose_claims = input.observations.iter().try_fold(0usize, |total, record| {
        let total = total.checked_add(record.input_purposes.len())?;
        total.checked_add(record.output_purposes.len())
    });
    if purpose_claims.is_none_or(|count| count > limits.processing.bitcoin.max_purpose_claims()) {
        return Err(TransactionPreparationError::LimitExceeded("purpose claims"));
    }
    let evidence_refs = 3usize
        .checked_add(input.observations.len())
        .and_then(|count| count.checked_add(input.previous.len()))
        .and_then(|count| count.checked_add(input.spent.len()))
        .and_then(|count| count.checked_add(input.channels.len()))
        .and_then(|count| count.checked_add(candidates?))
        .and_then(|count| count.checked_add(purpose_claims?));
    if limits.processing.bitcoin.max_evidence_refs() == 0
        || evidence_refs.is_none_or(|count| count > limits.processing.bitcoin.max_evidence_refs())
    {
        return Err(TransactionPreparationError::LimitExceeded("evidence refs"));
    }
    let transaction_bytes = input
        .observations
        .iter()
        .chain(&input.previous)
        .map(|record| record.transaction.total_size())
        .chain(input.spent.iter().map(|record| record.output().size()))
        .try_fold(0usize, usize::checked_add);
    if transaction_bytes.is_none_or(|bytes| bytes > limits.processing.max_transaction_bytes) {
        return Err(TransactionPreparationError::LimitExceeded(
            "aggregate transaction bytes",
        ));
    }
    let script_bytes = input.ownership.iter().try_fold(0usize, |total, claim| {
        let bytes = match claim.target() {
            clams_bitcoin::OwnershipTarget::Script(script) => script.len(),
            clams_bitcoin::OwnershipTarget::OutPoint(_) => 0,
        };
        total.checked_add(bytes)
    });
    if script_bytes.is_none_or(|bytes| bytes > limits.ownership.max_script_bytes()) {
        return Err(TransactionPreparationError::LimitExceeded(
            "ownership script bytes",
        ));
    }
    Ok(())
}

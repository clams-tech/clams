#![doc = "Resolves a node-reported transaction from its evidence group into a normalized Bitcoin transaction with spend checks, and reads its confirmation time."]

use clams_bitcoin::archive::BitcoinArchiveRecord;
use clams_bitcoin::{OwnershipIndex, PrevoutInventory, TransactionRecord};
use clams_core::bitcoin::{
    BitcoinNormalization, BitcoinNormalizationLimits, BitcoinNormalizationRequest,
    normalize_bitcoin_transaction,
    processing::{BitcoinSpendCheck, BitcoinSpendIssue, check_transaction_spends},
};
use clams_journal::bitcoin::ResolvedBitcoinTransaction;
use clams_ledger::{DateTime, Utc};

use crate::{
    projection::bitcoin::BitcoinArchiveOptions, projection::process_bitcoin::EvidenceGroup,
};

#[doc = r" Resolves a transaction whose inclusion the node reports. The node stays the inclusion"]
#[doc = r" authority, so a chain confirmation of the same transaction is not consulted."]
pub(in crate::projection::process_bitcoin::node_wallet) fn resolve_node_reported_group(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
) -> Result<ResolvedBitcoinTransaction, String> {
    let records = group
        .records
        .iter()
        .filter(|record| {
            !matches!(record, BitcoinArchiveRecord::Confirmation(confirmation) if confirmation.txid == txid)
        })
        .cloned()
        .collect();
    resolve_group(
        &EvidenceGroup {
            records,
            spend_candidates: group.spend_candidates.clone(),
        },
        txid,
        options,
    )
}

#[doc = r" Reconciles exact transaction, parent, ownership, and purpose facts."]
#[doc = r" Unknown spend-set completeness does not stop resolution; observed conflicts fail."]
pub(in crate::projection::process_bitcoin::node_wallet) fn resolve_group(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
) -> Result<ResolvedBitcoinTransaction, String> {
    resolve_wallet_transaction(group, txid, options, false)
}

#[doc = "Resolves node-wallet facts, defaulting unspecified purposes to ordinary only after channel and other specialized transactions have been excluded."]
pub(in crate::projection::process_bitcoin::node_wallet) fn resolve_wallet_transaction(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
    ordinary: bool,
) -> Result<ResolvedBitcoinTransaction, String> {
    let prepared =
        crate::projection::bitcoin::prepare::prepare_evidence(group, txid, options, false)
            .map_err(|error| {
                format!("retained transaction evidence could not be assembled: {error}")
            })?;
    let limits = options.preparation;
    let ownership = OwnershipIndex::try_new(
        prepared.scope.network(),
        prepared.scope.sources().clone(),
        prepared.ownership.clone(),
        limits.ownership,
    )
    .map_err(|error| format!("retained ownership evidence is invalid: {error}"))?;
    let previous_records = prepared
        .previous
        .iter()
        .map(|previous| {
            TransactionRecord::new(
                &previous.transaction,
                previous.observed.clone(),
                previous.confirmation,
            )
        })
        .collect();
    let previous = PrevoutInventory::try_new(
        prepared.scope.network(),
        previous_records,
        prepared.spent.clone(),
        limits.inventory,
    )
    .map_err(|error| format!("retained previous transactions are invalid: {error}"))?;

    let processing = limits.processing.bitcoin;
    let normalization = BitcoinNormalizationLimits::try_new(
        processing.normalization().max_transaction_bytes(),
        processing.normalization().max_purpose_claims(),
        processing.normalization().max_evidence_refs(),
    )
    .map_err(|error| format!("transaction normalization bounds are invalid: {error}"))?;
    let mut normalized = Vec::with_capacity(prepared.observations.len());
    for observation in &prepared.observations {
        let request = BitcoinNormalizationRequest::new(
            &observation.transaction,
            &observation.observed,
            observation.confirmation,
            &observation.input_purposes,
            &observation.output_purposes,
        );
        let request = if ordinary {
            request
                .with_ordinary_purpose_defaults()
                .with_allocation(prepared.allocation.as_ref())
        } else {
            request
        };
        match normalize_bitcoin_transaction(request, &ownership, &previous, normalization)
            .map_err(|error| format!("transaction evidence could not be normalized: {error}"))?
        {
            BitcoinNormalization::Bound { observation, .. } => normalized.push(*observation),
            BitcoinNormalization::Incomplete { issues, .. } => {
                let gaps: Vec<String> = issues.iter().map(ToString::to_string).collect();
                return Err(format!(
                    "transaction evidence is incomplete: {}",
                    gaps.join("; ")
                ));
            }
        }

        let spend_check = check_transaction_spends(
            &observation.transaction,
            prepared.scope.snapshot(),
            prepared.scope.network(),
            &prepared.spends,
            processing.spends(),
        )
        .map_err(|error| format!("transaction spend evidence is invalid: {error}"))?;
        if let BitcoinSpendCheck::NeedsReview(issues) = spend_check
            && issues
                .iter()
                .any(|issue| !matches!(issue, BitcoinSpendIssue::UnknownCompleteness { .. }))
        {
            return Err("transaction has missing or competing spend evidence".into());
        }
    }
    if normalized.is_empty() {
        return Err("transaction group has no native observations".into());
    }
    let resolved = clams_journal::bitcoin::reconcile_observations(&normalized)
        .map_err(|error| format!("transaction observations could not be merged: {error}"))?;
    Ok(resolved)
}

#[doc = r" The block time of the transaction's retained chain confirmation. A transaction"]
#[doc = r" whose inputs belong to a peer cannot be resolved, but its confirmation can still"]
#[doc = r" time what the node reports about it."]
pub(in crate::projection::process_bitcoin::node_wallet) fn confirmation_time(
    group: &EvidenceGroup,
    txid: &str,
) -> Result<DateTime<Utc>, String> {
    let Some(confirmation) = group
        .records
        .iter()
        .filter_map(|record| {
            if let BitcoinArchiveRecord::Confirmation(confirmation) = record {
                Some(confirmation)
            } else {
                None
            }
        })
        .find(|confirmation| confirmation.txid == txid)
    else {
        return Err("the funding transaction has no retained chain confirmation".into());
    };
    DateTime::from_timestamp(
        confirmation.timestamp.seconds(),
        confirmation.timestamp.nanoseconds(),
    )
    .ok_or_else(|| "the funding confirmation time is outside the supported range".into())
}

#![doc = r" Pure, transaction-atomic channel opening composition from explicit evidence."]
mod bindings;
mod prepared;
mod types;
pub use prepared::*;
pub use types::*;
mod transaction;

use crate::bitcoin::processing::{BitcoinSpendCheck, check_transaction_spends};
use clams_bitcoin::funding::interpret_channel_funding;
use clams_journal::{
    channel::{ChannelPlanOutcome, plan_channel_funding},
    rules::AccountRules,
};
use clams_ledger::AssetId;

#[doc = r" Interprets one bounded raw funding transaction and atomically maps all plans."]
#[doc = r""]
#[doc = r" Caller evidence establishes network, ownership, chain inclusion and protocol"]
#[doc = r" authenticity. This function checks consistency and conservation; it never"]
#[doc = r" infers fee payers, chooses competing spends, or posts ordinary Bitcoin value"]
#[doc = r" separately from the channel transaction."]
#[must_use]
pub fn process_channel_funding(
    request: FundingRequest<'_>,
    asset: AssetId,
    rules: &AccountRules,
    limits: FundingProcessingLimits,
) -> FundingDisposition {
    match prepare_channel_funding(request, asset, limits) {
        FundingPreparationDisposition::Prepared(prepared) => match prepared.journalize(rules) {
            Ok(journals) => FundingDisposition::Posted(journals),
            Err(error) => FundingDisposition::Failed(error.into()),
        },
        FundingPreparationDisposition::Skipped(reason) => FundingDisposition::Skipped(reason),
        FundingPreparationDisposition::NeedsReview(reason) => {
            FundingDisposition::NeedsReview(reason)
        }
        FundingPreparationDisposition::Failed(error) => FundingDisposition::Failed(error),
    }
}

#[doc = r" Validates complete funding evidence before account assignment or lot composition."]
#[doc = r""]
#[doc = r" Only this preparation can construct a [`PreparedFunding`]. Reviews and failures"]
#[doc = r" never authorize any partial transaction."]
#[must_use]
pub fn prepare_channel_funding(
    request: FundingRequest<'_>,
    asset: AssetId,
    limits: FundingProcessingLimits,
) -> FundingPreparationDisposition {
    match validate_bounds(request, limits).and_then(|()| prepare(request, asset, limits)) {
        Ok(value) => value,
        Err(error) => FundingPreparationDisposition::Failed(error),
    }
}

fn validate_bounds(
    request: FundingRequest<'_>,
    limits: FundingProcessingLimits,
) -> Result<(), FundingFailure> {
    check_request_counts(request, limits)?;
    if request.network != request.ownership.network()
        || request.network != request.prevouts.network()
    {
        return Err(FundingFailure::Network);
    }
    check_prevout_bounds(request, limits)
}

fn check_request_counts(
    request: FundingRequest<'_>,
    limits: FundingProcessingLimits,
) -> Result<(), FundingFailure> {
    let maximum = limits.normalization.max_evidence_refs();
    if request.transaction.input.len() > limits.spends.max_input_sets()
        || request.protocol.len() > limits.protocol.max_observations
        || request.channels.len() > maximum / 3
        || request.fees.len() > maximum
        || request.input_purposes.len() > maximum
        || request.output_purposes.len() > maximum
        || request.transaction.total_size()
            > limits
                .protocol
                .max_transaction_bytes
                .min(limits.normalization.max_transaction_bytes())
    {
        return Err(FundingFailure::Limit);
    }
    let purposes = request
        .input_purposes
        .len()
        .checked_add(request.output_purposes.len())
        .and_then(|count| count.checked_add(request.protocol.len()))
        .ok_or(FundingFailure::Limit)?;
    if purposes > limits.normalization.max_purpose_claims() {
        return Err(FundingFailure::Limit);
    }
    let refs = purposes
        .checked_add(request.protocol.len())
        .and_then(|count| count.checked_add(request.fees.len()))
        .and_then(|count| count.checked_add(request.channels.len().checked_mul(3)?))
        .ok_or(FundingFailure::Limit)?;
    if refs > maximum {
        return Err(FundingFailure::Limit);
    }
    Ok(())
}

fn check_prevout_bounds(
    request: FundingRequest<'_>,
    limits: FundingProcessingLimits,
) -> Result<(), FundingFailure> {
    let maximum = limits.normalization.max_evidence_refs();
    let outpoints = request
        .transaction
        .input
        .iter()
        .map(|input| input.previous_output)
        .collect::<std::collections::BTreeSet<_>>();
    let mut previous = 0_usize;
    let mut bytes = request.transaction.total_size();
    for outpoint in outpoints {
        let full = request
            .prevouts
            .records_for_txid(outpoint.txid)
            .filter_map(|record| crate::bitcoin::output_at(record.transaction(), outpoint.vout));
        let spent = request
            .prevouts
            .spent_records()
            .iter()
            .filter(|record| record.outpoint() == outpoint)
            .map(clams_bitcoin::SpentOutputRecord::output);
        for output in full.chain(spent) {
            bytes = bytes
                .checked_add(output.size())
                .ok_or(FundingFailure::Limit)?;
            if bytes > limits.normalization.max_transaction_bytes() || previous >= maximum {
                return Err(FundingFailure::Limit);
            }
            previous = previous.checked_add(1).ok_or(FundingFailure::Limit)?;
        }
    }
    Ok(())
}

fn prepare(
    request: FundingRequest<'_>,
    asset: AssetId,
    limits: FundingProcessingLimits,
) -> Result<FundingPreparationDisposition, FundingFailure> {
    let active_spend = if let Some(assertion) = request.active_spend {
        use crate::bitcoin::processing::{
            ActiveChainSpendOutcome, ActiveChainSpendRequest, prepare_active_chain_spends,
        };
        let Some(confirmation) = request.confirmation else {
            return Ok(FundingPreparationDisposition::NeedsReview(
                FundingReview::Spends,
            ));
        };
        match prepare_active_chain_spends(
            ActiveChainSpendRequest {
                transaction: request.transaction,
                confirmation,
                network: request.network,
                snapshot: request.snapshot,
                spends: request.spends,
                assertion,
            },
            limits.spends,
        )? {
            ActiveChainSpendOutcome::Selected(value) => Some(value),
            ActiveChainSpendOutcome::NeedsReview(_) => {
                return Ok(FundingPreparationDisposition::NeedsReview(
                    FundingReview::Spends,
                ));
            }
        }
    } else {
        None
    };
    let spends = active_spend
        .as_ref()
        .map_or(request.spends, |value| value.selected());
    let request = FundingRequest { spends, ..request };
    let spend_check = check_transaction_spends(
        request.transaction,
        request.snapshot,
        request.network,
        request.spends,
        limits.spends,
    );
    let spend_check = spend_check?;
    let interpretation = interpret_channel_funding(
        request.network,
        request.transaction,
        request.protocol,
        limits.protocol,
    )?;
    if !interpretation.reviews().is_empty() {
        return Ok(FundingPreparationDisposition::NeedsReview(
            FundingReview::Protocol,
        ));
    }
    if interpretation.channels().is_empty() {
        return Ok(FundingPreparationDisposition::NeedsReview(
            FundingReview::NoChannels,
        ));
    }
    let channels = bindings::channels(request, interpretation.channels())?;
    let Some(transaction) = transaction::normalize(request, &channels, limits)? else {
        return Ok(FundingPreparationDisposition::NeedsReview(
            FundingReview::IncompleteBitcoin,
        ));
    };
    if !matches!(spend_check, BitcoinSpendCheck::Clear) {
        return Ok(FundingPreparationDisposition::NeedsReview(
            FundingReview::Spends,
        ));
    }
    match plan_channel_funding(&transaction, &channels, asset)? {
        ChannelPlanOutcome::NeedsReview(reason) => Ok(FundingPreparationDisposition::NeedsReview(
            FundingReview::Accounting(reason),
        )),
        ChannelPlanOutcome::Skipped(reason) => Ok(FundingPreparationDisposition::Skipped(reason)),
        ChannelPlanOutcome::Planned(plans) => {
            let origin = crate::bitcoin::transaction_origin::<FundingFailure>(
                request.network,
                request.transaction.compute_txid(),
            )?;
            Ok(FundingPreparationDisposition::Prepared(Box::new(
                PreparedFunding::new(transaction, channels, plans, origin, asset),
            )))
        }
    }
}

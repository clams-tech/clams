#![doc = "Preparation of node-wallet wallet receipts."]
use super::{
    MAX_NODE_WALLET_WALLET_RECEIPT_ITEMS, NodeWalletReceipt, NodeWalletReceiptAmountReason,
    NodeWalletReceiptAudit, NodeWalletReceiptInclusion, NodeWalletReceiptMetadataReason,
    NodeWalletReceiptOutcome, NodeWalletReceiptOwnedOutput, NodeWalletReceiptOwnershipReason,
    NodeWalletReceiptRequest, NodeWalletReceiptReview, NodeWalletReceiptReviewReason,
    NodeWalletReceiptShapeReason, NodeWalletReceiptSourceReason, NodeWalletTransactionPurpose,
};
use bitcoin::hashes::Hash;
use clams_journal::bitcoin::{PlanOutcome, plan_node_wallet_external_receipt_at};
use clams_ledger::{DateTime, Utc};
use clams_source::transactions::NativeTransactionKind;

#[doc = r" Validates and plans one candidate receipt from retained LND transaction history."]
#[doc = r""]
#[doc = r" Each input must be explicitly reported outside the single mapped node wallet;"]
#[doc = r" every output ownership flag must be present; and the receipt is the exact consensus"]
#[doc = r" value of outputs marked owned. Confirmed inclusion metadata"]
#[doc = r" and a valid transaction timestamp are required. The caller must invoke this only"]
#[doc = r" under the persisted opt-in policy and after excluding specialized transaction"]
#[doc = r" reservations. The returned plan uses transaction time, never a synthesized"]
#[doc = r" generic Bitcoin confirmation."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a journal planning error if deterministic plan identifiers cannot be"]
#[doc = r" represented."]
pub fn prepare_node_wallet_receipt(
    request: NodeWalletReceiptRequest<'_>,
) -> Result<NodeWalletReceiptOutcome, clams_journal::bitcoin::PlanError> {
    let txid = request.record.transaction().compute_txid();
    if let Some(reason) = candidate_review(&request) {
        return Ok(review(&request, txid, reason));
    }
    let transaction = request.record.transaction();
    if transaction.is_coinbase() {
        return Ok(review(
            &request,
            txid,
            NodeWalletReceiptReviewReason::Shape(NodeWalletReceiptShapeReason::Coinbase),
        ));
    }
    if let Some(reason) = shape_review(&request) {
        return Ok(review(&request, txid, reason));
    }
    if let Some(reason) = input_review(&request) {
        return Ok(review(&request, txid, reason));
    }
    let (amount_sats, owned_outputs) = match owned_output_total(&request) {
        Ok(outputs) => outputs,
        Err(reason) => return Ok(review(&request, txid, reason)),
    };
    let (inclusion, effective_at) = match inclusion_and_time(&request) {
        Ok(facts) => facts,
        Err(reason) => return Ok(review(&request, txid, reason)),
    };
    let planned = plan_node_wallet_external_receipt_at(
        request.network,
        txid,
        request.node_wallet,
        request.asset,
        effective_at,
        amount_sats,
    )?;
    let PlanOutcome::Planned(plan) = planned else {
        return Ok(review(
            &request,
            txid,
            NodeWalletReceiptReviewReason::PlannerOutcome,
        ));
    };
    let audit = NodeWalletReceiptAudit::new(
        &request,
        amount_sats,
        effective_at,
        inclusion,
        owned_outputs,
    );
    Ok(NodeWalletReceiptOutcome::Receipt(NodeWalletReceipt::new(
        plan, audit,
    )))
}

fn candidate_review(
    request: &NodeWalletReceiptRequest<'_>,
) -> Option<NodeWalletReceiptReviewReason> {
    if request.record.kind() != NativeTransactionKind::LndGetTransactions {
        return Some(NodeWalletReceiptReviewReason::Source(
            NodeWalletReceiptSourceReason::WrongNativeProtocol,
        ));
    }
    if request.source_wallet != request.node_wallet {
        return Some(NodeWalletReceiptReviewReason::Source(
            NodeWalletReceiptSourceReason::SourceWalletMismatch,
        ));
    }
    (request.purpose != NodeWalletTransactionPurpose::Ordinary).then_some(
        NodeWalletReceiptReviewReason::Source(NodeWalletReceiptSourceReason::SpecializedPurpose(
            request.purpose,
        )),
    )
}

fn shape_review(request: &NodeWalletReceiptRequest<'_>) -> Option<NodeWalletReceiptReviewReason> {
    let transaction = request.record.transaction();
    if transaction.input.is_empty() || transaction.output.is_empty() {
        return Some(NodeWalletReceiptReviewReason::Shape(
            NodeWalletReceiptShapeReason::EmptyTransactionShape,
        ));
    }
    [
        transaction.input.len(),
        transaction.output.len(),
        request.record.previous_outpoints().len(),
        request.record.output_ownership().len(),
    ]
    .into_iter()
    .any(|count| count > MAX_NODE_WALLET_WALLET_RECEIPT_ITEMS)
    .then_some(NodeWalletReceiptReviewReason::Shape(
        NodeWalletReceiptShapeReason::ItemLimitExceeded,
    ))
}

fn input_review(request: &NodeWalletReceiptRequest<'_>) -> Option<NodeWalletReceiptReviewReason> {
    let transaction = request.record.transaction();
    let inputs = request.record.previous_outpoints();
    if inputs.len() != transaction.input.len() {
        return Some(NodeWalletReceiptReviewReason::Ownership(
            NodeWalletReceiptOwnershipReason::PreviousOutpointRowsIncomplete,
        ));
    }
    for (position, (native, consensus)) in inputs.iter().zip(&transaction.input).enumerate() {
        let Ok(input_index) = u32::try_from(position) else {
            return Some(NodeWalletReceiptReviewReason::Shape(
                NodeWalletReceiptShapeReason::ItemLimitExceeded,
            ));
        };
        if native.input_index() != input_index || native.outpoint() != consensus.previous_output {
            return Some(NodeWalletReceiptReviewReason::Ownership(
                NodeWalletReceiptOwnershipReason::PreviousOutpointRowsIncomplete,
            ));
        }
        match native.is_our_output() {
            Some(false) => {}
            Some(true) => {
                return Some(NodeWalletReceiptReviewReason::Ownership(
                    NodeWalletReceiptOwnershipReason::NodeOwnedInput { input_index },
                ));
            }
            None => {
                return Some(NodeWalletReceiptReviewReason::Ownership(
                    NodeWalletReceiptOwnershipReason::UnknownInputOwnership { input_index },
                ));
            }
        }
    }
    None
}

fn owned_output_total(
    request: &NodeWalletReceiptRequest<'_>,
) -> Result<(u64, Vec<NodeWalletReceiptOwnedOutput>), NodeWalletReceiptReviewReason> {
    let transaction = request.record.transaction();
    let ownership = request.record.output_ownership();
    if ownership.len() != transaction.output.len() {
        return Err(NodeWalletReceiptReviewReason::Ownership(
            NodeWalletReceiptOwnershipReason::OutputOwnershipRowsIncomplete,
        ));
    }
    let mut owned_outputs = Vec::new();
    let mut amount_sats = 0_u64;
    for ((native, consensus), output_index) in ownership.iter().zip(&transaction.output).zip(0u32..)
    {
        if native.output_index() != output_index {
            return Err(NodeWalletReceiptReviewReason::Ownership(
                NodeWalletReceiptOwnershipReason::OutputOwnershipRowsIncomplete,
            ));
        }
        match native.is_our_address() {
            Some(true) if consensus.value.to_sat() > 0 => {
                amount_sats = amount_sats.checked_add(consensus.value.to_sat()).ok_or(
                    NodeWalletReceiptReviewReason::Amount(
                        NodeWalletReceiptAmountReason::OwnedOutputAmountOverflow,
                    ),
                )?;
                owned_outputs.push(NodeWalletReceiptOwnedOutput::new(
                    output_index,
                    consensus.value.to_sat(),
                ));
            }
            Some(true | false) => {}
            None => {
                return Err(NodeWalletReceiptReviewReason::Ownership(
                    NodeWalletReceiptOwnershipReason::UnknownOutputOwnership { vout: output_index },
                ));
            }
        }
    }
    if amount_sats == 0 {
        return Err(NodeWalletReceiptReviewReason::Amount(
            NodeWalletReceiptAmountReason::NoPositiveOwnedOutput,
        ));
    }
    Ok((amount_sats, owned_outputs))
}

fn inclusion_and_time(
    request: &NodeWalletReceiptRequest<'_>,
) -> Result<(NodeWalletReceiptInclusion, DateTime<Utc>), NodeWalletReceiptReviewReason> {
    let observed = request.record.observed();
    let (Some(block_hash), Some(height), Some(confirmations)) = (
        observed.block_hash,
        observed.block_height,
        observed.confirmations,
    ) else {
        return Err(NodeWalletReceiptReviewReason::Metadata(
            NodeWalletReceiptMetadataReason::InvalidInclusionMetadata,
        ));
    };
    let (Ok(height), Ok(confirmations)) = (u32::try_from(height), u32::try_from(confirmations))
    else {
        return Err(NodeWalletReceiptReviewReason::Metadata(
            NodeWalletReceiptMetadataReason::InvalidInclusionMetadata,
        ));
    };
    if block_hash.to_byte_array().iter().all(|byte| *byte == 0) || height == 0 || confirmations == 0
    {
        return Err(NodeWalletReceiptReviewReason::Metadata(
            NodeWalletReceiptMetadataReason::InvalidInclusionMetadata,
        ));
    }
    let timestamp_seconds = observed
        .timestamp_seconds
        .filter(|timestamp| *timestamp > 0)
        .ok_or(NodeWalletReceiptReviewReason::Metadata(
            NodeWalletReceiptMetadataReason::InvalidTransactionTimestamp,
        ))?;
    let effective_at = DateTime::<Utc>::from_timestamp(timestamp_seconds, 0).ok_or(
        NodeWalletReceiptReviewReason::Metadata(
            NodeWalletReceiptMetadataReason::InvalidTransactionTimestamp,
        ),
    )?;
    Ok((
        NodeWalletReceiptInclusion::new(block_hash, height, confirmations),
        effective_at,
    ))
}

fn review(
    request: &NodeWalletReceiptRequest<'_>,
    txid: bitcoin::Txid,
    reason: NodeWalletReceiptReviewReason,
) -> NodeWalletReceiptOutcome {
    NodeWalletReceiptOutcome::NeedsReview(NodeWalletReceiptReview::new(
        request.network,
        txid,
        request.source_evidence.clone(),
        reason,
    ))
}

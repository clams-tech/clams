#![doc = "Plans ordinary LND wallet spending and receipts after excluding channel transactions and other owned wallets."]

use crate::projection::process_bitcoin::node_wallet::review_text;
use bitcoin::Network;
use clams_bitcoin::EvidenceRef;
use clams_bitcoin::archive::{ArchivePurpose, BitcoinArchiveRecord};
use clams_core::node_wallet::{
    NodeWalletReceiptOutcome, NodeWalletReceiptRequest, NodeWalletTransactionPurpose,
    prepare_node_wallet_receipt,
};
use clams_ledger::AssetId;
use clams_source::transactions::NativeTransactionRecord;

use crate::projection::bitcoin::BitcoinArchiveOptions;
use crate::projection::process_bitcoin::EvidenceGroup;

use super::super::super::common::{
    channel_close_purpose, channel_supports, decode_lnd_transaction, evidence_ref,
    has_wallet_transaction_binding, network, other_wallet_owns,
};
use super::{Candidate, check_spends};

pub(in crate::projection::process_bitcoin::node_wallet::receipt) struct PreparedTransaction {
    pub plan: Option<clams_journal::JournalPlan>,
    pub network: Network,
}

#[doc = r" Prepares an ordinary LND wallet transaction, or `None` when another owned wallet shares"]
#[doc = r" the transaction's value."]
pub(in crate::projection::process_bitcoin::node_wallet::receipt) fn prepare_native_transaction(
    group: &EvidenceGroup,
    txid: &str,
    candidate: &Candidate<'_>,
    options: &BitcoinArchiveOptions,
    asset: AssetId,
) -> Result<Option<PreparedTransaction>, (&'static str, String)> {
    let Some(native) = validate_native_candidate(group, txid, candidate)? else {
        return Ok(None);
    };
    let plan = if native
        .record
        .previous_outpoints()
        .iter()
        .any(|input| input.is_our_output() == Some(true))
    {
        let resolved =
            super::super::super::common::resolve_wallet_transaction(group, txid, options, true)
                .map_err(|reason| ("transaction_evidence_unavailable", reason))?;
        match clams_journal::bitcoin::plan_bitcoin_transaction(&resolved, asset)
            .map_err(|error| ("withdrawal_planning_failed", error.to_string()))?
        {
            clams_journal::bitcoin::PlanOutcome::Planned(plan) => Some(plan),
            clams_journal::bitcoin::PlanOutcome::Skipped(_) => None,
            clams_journal::bitcoin::PlanOutcome::NeedsReview(reason) => {
                return Err((
                    "native_wallet_spend_review",
                    serde_json::to_string(&reason)
                        .map_err(|error| ("invalid_review_detail", error.to_string()))?,
                ));
            }
        }
    } else {
        validate_archive_evidence(group, txid, &native, options)?;
        let request = NodeWalletReceiptRequest::new(
            &native.record,
            &native.source_evidence,
            candidate.source.connection_id,
            candidate.source.connection_id,
            native.network,
            asset,
            NodeWalletTransactionPurpose::Ordinary,
        );
        Some(receipt_plan(request)?)
    };
    Ok(Some(PreparedTransaction {
        plan,
        network: native.network,
    }))
}

fn receipt_plan(
    request: NodeWalletReceiptRequest<'_>,
) -> Result<clams_journal::JournalPlan, (&'static str, String)> {
    let outcome = prepare_node_wallet_receipt(request).map_err(|error| {
        (
            "receipt_planning_failed",
            format!("receipt plan could not be built: {error}"),
        )
    })?;
    match outcome {
        NodeWalletReceiptOutcome::Receipt(receipt) => Ok(receipt.plan().clone()),
        NodeWalletReceiptOutcome::NeedsReview(review) => Err((
            "native_wallet_receipt_review",
            format!(
                "native LND receipt evidence requires review: {}",
                review_text::wallet_receipt_reason_text(review.reason())
            ),
        )),
    }
}

struct NativeCandidate {
    record: NativeTransactionRecord,
    source_evidence: EvidenceRef,
    network: Network,
}

#[doc = r" The node's exact receipt evidence, or `None` when another owned wallet owns an"]
#[doc = r" input or output of this ordinary wallet transaction, so it is not an external receipt."]
fn validate_native_candidate(
    group: &EvidenceGroup,
    txid: &str,
    candidate: &Candidate<'_>,
) -> Result<Option<NativeCandidate>, (&'static str, String)> {
    let Ok(parsed_txid) = txid.parse::<bitcoin::Txid>() else {
        return Err((
            "invalid_transaction_id",
            "requested txid is invalid".to_owned(),
        ));
    };
    let record = decode_lnd_transaction(candidate.support)
        .map_err(|reason| ("invalid_native_transaction", reason))?;
    let transaction = record.transaction();
    if let Some(close) = channel_close_purpose(group, candidate.lnd, &record)
        .map_err(|reason| ("invalid_channel_record", reason))?
    {
        return Err((
            "channel_close_unjournaled",
            format!(
                "{} transaction named by {} is not an external receipt and was not journaled as a close",
                close.purpose.label(),
                close.source.record
            ),
        ));
    }
    let network = network(candidate.source).map_err(|reason| ("invalid_network", reason))?;
    if !has_wallet_transaction_binding(
        group,
        parsed_txid,
        &candidate.lnd.wallet_source,
        &candidate.lnd.provider_source,
        &candidate.support.evidence.record,
        candidate.source.connection_id,
        record.raw_transaction_bytes(),
    ) {
        return Err((
            "missing_wallet_transaction_binding",
            "no exact raw-transaction wallet observation is bound to this LND node".to_owned(),
        ));
    }
    if has_specialized_purpose(group, candidate.lnd, parsed_txid)
        .map_err(|reason| ("invalid_channel_record", reason))?
    {
        return Err((
            "specialized_transaction_purpose",
            "funding, close, sweep, or other specialized purpose cannot use the receipt path"
                .to_owned(),
        ));
    }
    if other_wallet_owns(group, candidate.source.connection_id, transaction)
        .map_err(|reason| ("transaction_evidence_unavailable", reason))?
    {
        return Ok(None);
    }
    if candidate.support.evidence.record != format!("lnd-transaction:{txid}") {
        return Err((
            "native_evidence_identity_mismatch",
            "retained LND evidence locator differs from the requested transaction".to_owned(),
        ));
    }
    let source_evidence = evidence_ref(&candidate.support.evidence)
        .map_err(|reason| ("invalid_source_evidence", reason))?;
    Ok(Some(NativeCandidate {
        record,
        source_evidence,
        network,
    }))
}

fn validate_archive_evidence(
    group: &EvidenceGroup,
    txid: &str,
    native: &NativeCandidate,
    options: &BitcoinArchiveOptions,
) -> Result<(), (&'static str, String)> {
    let prepared =
        crate::projection::bitcoin::prepare::prepare_evidence(group, txid, options, false)
            .map_err(|reason| ("transaction_evidence_unavailable", reason))?;
    if prepared.scope.network() != native.network {
        return Err((
            "transaction_scope_mismatch",
            "prepared transaction scope differs from the LND source network".to_owned(),
        ));
    }
    check_spends(&prepared, native.record.transaction(), options)
        .map_err(|reason| ("spend_evidence_conflict", reason))
}

fn has_specialized_purpose(
    group: &EvidenceGroup,
    lnd: &super::super::super::super::LndSource,
    txid: bitcoin::Txid,
) -> Result<bool, String> {
    if !channel_supports(group, lnd, txid)?.is_empty() {
        return Ok(true);
    }
    let txid = txid.to_string();
    Ok(group.records.iter().any(|record| match record {
        BitcoinArchiveRecord::FundingApplication(value) => value.txid == txid,
        BitcoinArchiveRecord::ClosingApplication(value) => value.txid == txid,
        BitcoinArchiveRecord::Purpose(value) => {
            value.txid == txid && value.purpose != ArchivePurpose::Ordinary
        }
        BitcoinArchiveRecord::Scope(_)
        | BitcoinArchiveRecord::NativeTransaction(_)
        | BitcoinArchiveRecord::Transaction(_)
        | BitcoinArchiveRecord::PreviousTransaction(_)
        | BitcoinArchiveRecord::SpentOutputs(_)
        | BitcoinArchiveRecord::Ownership(_)
        | BitcoinArchiveRecord::Confirmation(_)
        | BitcoinArchiveRecord::Channel(_)
        | BitcoinArchiveRecord::ChannelCoverage(_)
        | BitcoinArchiveRecord::SpendSet(_)
        | BitcoinArchiveRecord::Support(_)
        | BitcoinArchiveRecord::ChainMovement(_) => false,
    }))
}

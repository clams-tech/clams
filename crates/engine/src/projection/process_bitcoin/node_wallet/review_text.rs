#![doc = r" Review text for node-wallet Bitcoin issues, rendered from typed facts."]

use clams_bitcoin::EvidenceRef;
use clams_core::bitcoin::processing::BitcoinSpendIssue;
use clams_core::node_wallet_funding::{
    NodeWalletFundingReviewReason, NodeWalletPushReview, NodeWalletTransactionReview,
};
use clams_source::transactions::NativeTransactionObservation;

mod wallet_reason;

pub(super) use wallet_reason::wallet_receipt_reason_text;

fn evidence_text(evidence: &EvidenceRef) -> String {
    format!("{}/{}", evidence.source(), evidence.record())
}

fn spend_issue_text(issue: &BitcoinSpendIssue) -> String {
    match issue {
        BitcoinSpendIssue::MissingInputSet { previous_output } => {
            format!("missing input set: previous_output={previous_output}")
        }
        BitcoinSpendIssue::UnknownCompleteness { previous_output } => {
            format!("unknown completeness: previous_output={previous_output}")
        }
        BitcoinSpendIssue::MissingCurrentTransaction {
            previous_output,
            txid,
        } => format!("missing current transaction: previous_output={previous_output} txid={txid}"),
        BitcoinSpendIssue::ConflictingSpends {
            previous_output,
            candidates,
        } => {
            let candidates: Vec<String> = candidates
                .iter()
                .map(|candidate| {
                    let evidence: Vec<String> =
                        candidate.evidence().iter().map(evidence_text).collect();
                    format!("{}[{}]", candidate.txid(), evidence.join(","))
                })
                .collect();
            format!(
                "conflicting spends: previous_output={previous_output} candidates={}",
                candidates.join(";")
            )
        }
    }
}

pub(super) fn spend_issues_text(issues: &[BitcoinSpendIssue]) -> String {
    let texts: Vec<String> = issues.iter().map(spend_issue_text).collect();
    texts.join("; ")
}

fn optional_text<T: std::fmt::Display>(value: Option<T>) -> String {
    value.map_or_else(|| "none".to_owned(), |value| value.to_string())
}

pub(super) fn observation_text(observation: &NativeTransactionObservation) -> String {
    format!(
        "block_height={} block_hash={} confirmations={} timestamp_seconds={} transaction_index={}",
        optional_text(observation.block_height),
        optional_text(observation.block_hash),
        optional_text(observation.confirmations),
        optional_text(observation.timestamp_seconds),
        optional_text(observation.transaction_index),
    )
}

pub(super) fn review_reason_text(
    reason: &NodeWalletFundingReviewReason,
) -> Result<String, serde_json::Error> {
    let code = reason.code();
    Ok(match reason {
        NodeWalletFundingReviewReason::Push(NodeWalletPushReview::PushExceedsCapacity {
            amount_msats,
        }) => format!("{code}: amount_msats={amount_msats}"),
        NodeWalletFundingReviewReason::Transaction(
            NodeWalletTransactionReview::UnsupportedTransactionRole { location },
        ) => format!("{code}: location={location}"),
        NodeWalletFundingReviewReason::Transaction(
            NodeWalletTransactionReview::MissingInputAmount { previous_output },
        ) => format!("{code}: previous_output={previous_output}"),
        NodeWalletFundingReviewReason::WalletOutsideEvidenceScope { connection } => {
            format!("{code}: connection={connection}")
        }
        NodeWalletFundingReviewReason::ContributionsUnsupported {
            local_sats,
            remote_sats,
        } => format!(
            "{code}: local_sats={} remote_sats={}",
            optional_text(*local_sats),
            optional_text(*remote_sats)
        ),
        NodeWalletFundingReviewReason::Channel(reason) => {
            format!("{code}: {}", serde_json::to_string(reason)?)
        }
        NodeWalletFundingReviewReason::UnsupportedProtocol
        | NodeWalletFundingReviewReason::GenericConfirmationPresent
        | NodeWalletFundingReviewReason::InvalidNodeConfirmation
        | NodeWalletFundingReviewReason::FundingOutputMissing
        | NodeWalletFundingReviewReason::InitiatorUnavailable
        | NodeWalletFundingReviewReason::CapacityUnavailable
        | NodeWalletFundingReviewReason::OpenerMismatch
        | NodeWalletFundingReviewReason::Transaction(_) => code.to_owned(),
    })
}

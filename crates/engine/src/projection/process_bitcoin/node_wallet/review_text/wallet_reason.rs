#![doc = "Review text for node-wallet wallet transaction purposes and receipt reasons."]

use clams_core::node_wallet::{
    NodeWalletReceiptAmountReason, NodeWalletReceiptMetadataReason,
    NodeWalletReceiptOwnershipReason, NodeWalletReceiptReviewReason, NodeWalletReceiptShapeReason,
    NodeWalletReceiptSourceReason, NodeWalletTransactionPurpose,
};

const fn purpose_text(purpose: NodeWalletTransactionPurpose) -> &'static str {
    match purpose {
        NodeWalletTransactionPurpose::Ordinary => "ordinary",
        NodeWalletTransactionPurpose::ChannelFunding => "channel_funding",
        NodeWalletTransactionPurpose::ChannelClose => "channel_close",
        NodeWalletTransactionPurpose::ChannelSweep => "channel_sweep",
        NodeWalletTransactionPurpose::Unknown => "unknown",
    }
}

pub(in crate::projection::process_bitcoin::node_wallet) fn wallet_receipt_reason_text(
    reason: &NodeWalletReceiptReviewReason,
) -> String {
    match reason {
        NodeWalletReceiptReviewReason::Source(reason) => source_text(reason),
        NodeWalletReceiptReviewReason::Shape(reason) => shape_text(reason).to_owned(),
        NodeWalletReceiptReviewReason::Ownership(reason) => ownership_text(reason),
        NodeWalletReceiptReviewReason::Amount(reason) => amount_text(reason),
        NodeWalletReceiptReviewReason::Metadata(reason) => metadata_text(reason).to_owned(),
        NodeWalletReceiptReviewReason::PlannerOutcome => "planner outcome".to_owned(),
    }
}

fn source_text(reason: &NodeWalletReceiptSourceReason) -> String {
    match reason {
        NodeWalletReceiptSourceReason::WrongNativeProtocol => "wrong native protocol".to_owned(),
        NodeWalletReceiptSourceReason::SourceWalletMismatch => "source wallet mismatch".to_owned(),
        NodeWalletReceiptSourceReason::SpecializedPurpose(purpose) => {
            format!("specialized purpose: {}", purpose_text(*purpose))
        }
    }
}

const fn shape_text(reason: &NodeWalletReceiptShapeReason) -> &'static str {
    match reason {
        NodeWalletReceiptShapeReason::Coinbase => "coinbase",
        NodeWalletReceiptShapeReason::EmptyTransactionShape => "empty transaction shape",
        NodeWalletReceiptShapeReason::ItemLimitExceeded => "item limit exceeded",
    }
}

fn ownership_text(reason: &NodeWalletReceiptOwnershipReason) -> String {
    match reason {
        NodeWalletReceiptOwnershipReason::PreviousOutpointRowsIncomplete => {
            "previous outpoint rows incomplete".to_owned()
        }
        NodeWalletReceiptOwnershipReason::NodeOwnedInput { input_index } => {
            format!("node owned input: input_index={input_index}")
        }
        NodeWalletReceiptOwnershipReason::UnknownInputOwnership { input_index } => {
            format!("unknown input ownership: input_index={input_index}")
        }
        NodeWalletReceiptOwnershipReason::OutputOwnershipRowsIncomplete => {
            "output ownership rows incomplete".to_owned()
        }
        NodeWalletReceiptOwnershipReason::UnknownOutputOwnership { vout } => {
            format!("unknown output ownership: vout={vout}")
        }
    }
}

fn amount_text(reason: &NodeWalletReceiptAmountReason) -> String {
    match reason {
        NodeWalletReceiptAmountReason::NoPositiveOwnedOutput => {
            "no positive owned output".to_owned()
        }
        NodeWalletReceiptAmountReason::OwnedOutputAmountOverflow => {
            "owned output amount overflow".to_owned()
        }
    }
}

const fn metadata_text(reason: &NodeWalletReceiptMetadataReason) -> &'static str {
    match reason {
        NodeWalletReceiptMetadataReason::InvalidInclusionMetadata => "invalid inclusion metadata",
        NodeWalletReceiptMetadataReason::InvalidTransactionTimestamp => {
            "invalid transaction timestamp"
        }
    }
}

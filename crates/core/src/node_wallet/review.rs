#![doc = "Outcome and review types for node-wallet wallet receipts."]
use super::{NodeWalletReceipt, NodeWalletReceiptReviewReason};
use bitcoin::Network;
use clams_bitcoin::EvidenceRef;

#[doc = r" Outcome of preparing one candidate native LND transaction."]
#[derive(Debug)]
pub enum NodeWalletReceiptOutcome {
    #[doc = r" The exact owned receipt was planned and its assumptions retained."]
    Receipt(NodeWalletReceipt),
    #[doc = r" Evidence is missing, inconsistent, or outside this narrow path."]
    NeedsReview(NodeWalletReceiptReview),
}

#[doc = r" A structured explanation for leaving a candidate out of automatic receipt planning."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletReceiptReview {
    txid: bitcoin::Txid,
    network: Network,
    source_evidence: EvidenceRef,
    reason: NodeWalletReceiptReviewReason,
}

impl NodeWalletReceiptReview {
    pub(super) const fn new(
        network: Network,
        txid: bitcoin::Txid,
        source_evidence: EvidenceRef,
        reason: NodeWalletReceiptReviewReason,
    ) -> Self {
        Self {
            txid,
            network,
            source_evidence,
            reason,
        }
    }

    #[doc = r" Exact transaction identity requiring review."]
    #[must_use]
    pub const fn txid(&self) -> bitcoin::Txid {
        self.txid
    }

    #[doc = r" Bitcoin network for the source transaction requiring review."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Reason automatic receipt planning stopped."]
    #[must_use]
    pub const fn reason(&self) -> &NodeWalletReceiptReviewReason {
        &self.reason
    }

    #[doc = r" Source row retained when automatic receipt planning stopped."]
    #[must_use]
    pub const fn source_evidence(&self) -> &EvidenceRef {
        &self.source_evidence
    }
}

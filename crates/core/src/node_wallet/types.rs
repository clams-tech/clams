#![doc = "Receipt type and bounds for node-wallet wallet receipts."]
use super::NodeWalletReceiptRequest;
use bitcoin::{BlockHash, Network};
use clams_bitcoin::EvidenceRef;
use clams_journal::JournalPlan;
use clams_ledger::{ConnectionId, Timestamp};

#[doc = r" Maximum consensus inputs, outputs, or audit output rows retained per receipt."]
pub const MAX_NODE_WALLET_WALLET_RECEIPT_ITEMS: usize = 4096;

#[doc = r" A validated node-wallet receipt plan with retained source audit."]
#[non_exhaustive]
#[derive(Debug)]
pub struct NodeWalletReceipt {
    plan: JournalPlan,
    audit: NodeWalletReceiptAudit,
}

impl NodeWalletReceipt {
    pub(super) const fn new(plan: JournalPlan, audit: NodeWalletReceiptAudit) -> Self {
        Self { plan, audit }
    }

    #[doc = r" Returns the account-independent wallet debit and counterparty credit."]
    #[must_use]
    pub const fn plan(&self) -> &JournalPlan {
        &self.plan
    }

    #[doc = r" Returns node evidence, observed inclusion, and explicit accounting assumptions."]
    #[must_use]
    pub const fn audit(&self) -> &NodeWalletReceiptAudit {
        &self.audit
    }
}

#[doc = r" Exact positive consensus output included in the receipt amount."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeWalletReceiptOwnedOutput {
    vout: u32,
    amount_sats: u64,
}

impl NodeWalletReceiptOwnedOutput {
    pub(super) const fn new(vout: u32, amount_sats: u64) -> Self {
        Self { vout, amount_sats }
    }

    #[doc = r" Consensus output index explicitly marked as this node wallet's."]
    #[must_use]
    pub const fn vout(self) -> u32 {
        self.vout
    }

    #[doc = r" Exact consensus output value in satoshis."]
    #[must_use]
    pub const fn amount_sats(self) -> u64 {
        self.amount_sats
    }
}

#[doc = r" Node-reported block inclusion metadata retained separately from transaction time."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeWalletReceiptInclusion {
    block_hash: BlockHash,
    height: u32,
    confirmations: u32,
}

impl NodeWalletReceiptInclusion {
    pub(super) const fn new(block_hash: BlockHash, height: u32, confirmations: u32) -> Self {
        Self {
            block_hash,
            height,
            confirmations,
        }
    }

    #[doc = r" LND-reported containing block hash."]
    #[must_use]
    pub const fn block_hash(self) -> BlockHash {
        self.block_hash
    }

    #[doc = r" Positive LND-reported block height."]
    #[must_use]
    pub const fn height(self) -> u32 {
        self.height
    }

    #[doc = r" Positive LND-reported confirmation count."]
    #[must_use]
    pub const fn confirmations(self) -> u32 {
        self.confirmations
    }
}

#[doc = r" Evidence retained for a planned node-wallet wallet receipt."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeWalletReceiptAudit {
    txid: bitcoin::Txid,
    network: Network,
    source_evidence: EvidenceRef,
    node_wallet: ConnectionId,
    amount_sats: u64,
    effective_at: Timestamp,
    inclusion: NodeWalletReceiptInclusion,
    owned_outputs: Vec<NodeWalletReceiptOwnedOutput>,
}

impl NodeWalletReceiptAudit {
    pub(super) fn new(
        request: &NodeWalletReceiptRequest<'_>,
        amount_sats: u64,
        effective_at: Timestamp,
        inclusion: NodeWalletReceiptInclusion,
        owned_outputs: Vec<NodeWalletReceiptOwnedOutput>,
    ) -> Self {
        Self {
            txid: request.record.transaction().compute_txid(),
            network: request.network,
            source_evidence: request.source_evidence.clone(),
            node_wallet: request.node_wallet,
            amount_sats,
            effective_at,
            inclusion,
            owned_outputs,
        }
    }

    #[doc = r" Exact consensus transaction identity."]
    #[must_use]
    pub const fn txid(&self) -> bitcoin::Txid {
        self.txid
    }

    #[doc = r" Bitcoin network used for stable transaction identity."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Native record locator retained with this receipt."]
    #[must_use]
    pub const fn source_evidence(&self) -> &EvidenceRef {
        &self.source_evidence
    }

    #[doc = r" Connection representing the single LND node wallet ownership scope."]
    #[must_use]
    pub const fn node_wallet(&self) -> ConnectionId {
        self.node_wallet
    }

    #[doc = r" Exact incoming wallet value in satoshis."]
    #[must_use]
    pub const fn amount_sats(&self) -> u64 {
        self.amount_sats
    }

    #[doc = r" LND transaction timestamp used as journal effective time."]
    #[must_use]
    pub const fn effective_at(&self) -> Timestamp {
        self.effective_at
    }

    #[doc = r" Positive node-reported inclusion details, distinct from effective time."]
    #[must_use]
    pub const fn inclusion(&self) -> NodeWalletReceiptInclusion {
        self.inclusion
    }

    #[doc = r" Owned outputs whose exact values sum to the receipt amount."]
    #[must_use]
    pub fn owned_outputs(&self) -> &[NodeWalletReceiptOwnedOutput] {
        &self.owned_outputs
    }
}

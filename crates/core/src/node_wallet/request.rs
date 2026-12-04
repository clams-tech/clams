#![doc = "Request and purpose types for node-wallet wallet receipts."]
use bitcoin::Network;
use clams_bitcoin::EvidenceRef;
use clams_ledger::{AssetId, ConnectionId};
use clams_source::transactions::NativeTransactionRecord;

#[doc = r" Inputs for one candidate receipt from one LND node wallet."]
#[doc = r""]
#[doc = r" `source_wallet` is the caller's source-to-wallet binding. It must identify"]
#[doc = r" the same connection as `node_wallet`; the native ownership flags apply only"]
#[doc = r" within that node wallet's scope."]
#[non_exhaustive]
#[derive(Clone, Copy)]
pub struct NodeWalletReceiptRequest<'a> {
    pub(super) record: &'a NativeTransactionRecord,
    pub(super) source_evidence: &'a EvidenceRef,
    pub(super) source_wallet: ConnectionId,
    pub(super) node_wallet: ConnectionId,
    pub(super) network: Network,
    pub(super) asset: AssetId,
    pub(super) purpose: NodeWalletTransactionPurpose,
}

impl<'a> NodeWalletReceiptRequest<'a> {
    #[doc = r" Creates a borrowed candidate without validating it."]
    #[must_use]
    pub const fn new(
        record: &'a NativeTransactionRecord,
        source_evidence: &'a EvidenceRef,
        source_wallet: ConnectionId,
        node_wallet: ConnectionId,
        network: Network,
        asset: AssetId,
        purpose: NodeWalletTransactionPurpose,
    ) -> Self {
        Self {
            record,
            source_evidence,
            source_wallet,
            node_wallet,
            network,
            asset,
            purpose,
        }
    }
}

#[doc = r" Caller-side transaction classification after checking specialized reserves."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeWalletTransactionPurpose {
    #[doc = r" No known channel funding, closing, or sweep role applies."]
    Ordinary,
    #[doc = r" The transaction creates or changes channel funding."]
    ChannelFunding,
    #[doc = r" The transaction is a channel close or settlement."]
    ChannelClose,
    #[doc = r" The transaction sweeps a channel output or claim."]
    ChannelSweep,
    #[doc = r" The transaction's purpose is not established."]
    Unknown,
}

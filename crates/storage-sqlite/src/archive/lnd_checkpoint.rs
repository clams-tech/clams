#![doc = r" The LND checkpoint value."]

use bitcoin::Network;
use clams_ledger::ConnectionId;

use super::{
    chain_checkpoint::{ChainCheckpoint, SourceCursor},
    lnd_cursor::LndSyncMark,
    lnd_records::{
        LndChannelSnapshot, LndForward, LndInputAssertion, LndInvoice, LndOutputAssertion,
        LndPayment, LndWalletRow,
    },
};

#[doc = "Everything one round of LND work commits at once: records, wallet transactions and cursors."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LndCheckpoint {
    #[doc = "Wallet transactions (confirmed only), their connection links and the stream cursors."]
    pub chain: ChainCheckpoint,
    #[doc = "Invoices to insert or overwrite with the node's latest answer; a canceled answer removes the stored row."]
    pub invoices: Vec<LndInvoice>,
    #[doc = "Payments to insert or overwrite with the node's latest answer; a failed answer removes the stored row."]
    pub payments: Vec<LndPayment>,
    #[doc = "Forwards to insert or overwrite with the node's latest answer."]
    pub forwards: Vec<LndForward>,
    #[doc = "Output ownership answers for the wallet transactions in `chain`."]
    pub outputs: Vec<LndOutputAssertion>,
    #[doc = "Input ownership answers for the wallet transactions in `chain`."]
    pub inputs: Vec<LndInputAssertion>,
    #[doc = "Block and time answers for the wallet transactions in `chain`."]
    pub wallet: Vec<LndWalletRow>,
    #[doc = "A complete channel snapshot that replaces the stored rows of its state."]
    pub channels: Option<LndChannelSnapshot>,
    #[doc = "The sync completion mark; always counts as a change, so finishing a sync that wrote data is a revision even within the same second."]
    pub completion: Option<LndSyncMark>,
}

impl LndCheckpoint {
    #[doc = "Starts an empty checkpoint for `connection_id` on `network`."]
    #[must_use]
    pub const fn new(connection_id: ConnectionId, network: Network) -> Self {
        Self {
            chain: ChainCheckpoint::new(connection_id, network),
            invoices: Vec::new(),
            payments: Vec::new(),
            forwards: Vec::new(),
            outputs: Vec::new(),
            inputs: Vec::new(),
            wallet: Vec::new(),
            channels: None,
            completion: None,
        }
    }

    #[doc = "Adds the cursor entry that advances in the same commit as the records."]
    pub fn push_cursor(&mut self, cursor: SourceCursor) {
        self.chain.cursors.push(cursor);
    }
}

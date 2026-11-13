#![doc = r" The Liquid checkpoint value."]

use bitcoin::Txid;
use clams_ledger::ConnectionId;

use super::chain_checkpoint::{
    ConnectionTransaction, FrontierUpdate, ScanCompletion, SourceCursor, WatchedScript,
};
use super::full_pass::FullPass;

#[doc = "Maximum size in bytes of one stored Elements block header."]
pub const MAX_LIQUID_HEADER_BYTES: usize = 65_536;

#[doc = "One Elements consensus transaction, shared by every connection on the Liquid network."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiquidTransaction {
    #[doc = "Transaction id the provider reported, in the 32-byte encoding Bitcoin and Elements share."]
    pub txid: Txid,
    #[doc = "Elements consensus bytes, witness included."]
    pub bytes: Vec<u8>,
}

#[doc = "One unblinded native output, retained once by network and outpoint."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiquidOpenedOutput {
    #[doc = "Transaction that created this output."]
    pub txid: Txid,
    #[doc = "Output index."]
    pub vout: u32,
    #[doc = "Native asset identity bytes."]
    pub asset: [u8; 32],
    #[doc = "Exact atomic quantity."]
    pub value: u64,
    #[doc = "Output locking script bytes."]
    pub script: Vec<u8>,
}

#[doc = "Block coordinates for one Liquid height some connection touched."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiquidHeader {
    #[doc = "Block height."]
    pub height: u32,
    #[doc = "Block hash as read from the header or the provider."]
    pub hash: [u8; 32],
    #[doc = "Block time in Unix seconds."]
    pub time: u32,
    #[doc = "Elements header bytes, absent when the provider supplied hash and time directly."]
    pub header: Option<Vec<u8>>,
}

#[doc = "Everything one round of Liquid chain work commits at once."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiquidCheckpoint {
    #[doc = "Connection the checkpoint belongs to."]
    pub connection_id: ConnectionId,
    #[doc = "Network key all transactions and headers belong to: the genesis block hash in canonical hex."]
    #[doc = "The write stores it on the connection as the genesis its source reported."]
    pub network: String,
    #[doc = "The network's L-BTC, set on the connection's first sync; registered unless an asset already"]
    #[doc = "holds its reference or its code."]
    pub policy_asset: Option<crate::api::catalogue::AssetDefinition>,
    #[doc = "Transactions to store once per network; existing ones are kept."]
    pub transactions: Vec<LiquidTransaction>,
    #[doc = "Opened wallet outputs committed with these transactions and cursor."]
    pub opened_outputs: Vec<LiquidOpenedOutput>,
    #[doc = "Block coordinates to store or replace."]
    pub headers: Vec<LiquidHeader>,
    #[doc = "Connection transactions to insert or move to a new height."]
    pub connection_transactions: Vec<ConnectionTransaction>,
    #[doc = "Connection transactions to detach, applied before the upserts."]
    pub removed_transactions: Vec<Txid>,
    #[doc = "Watched scripts to insert or update."]
    pub watched_scripts: Vec<WatchedScript>,
    #[doc = "Provider cursors to store."]
    pub cursors: Vec<SourceCursor>,
    #[doc = "Scan frontier update."]
    pub frontier: Option<FrontierUpdate>,
    #[doc = "Completion marker, when the scan finished."]
    pub completion: Option<ScanCompletion>,
    #[doc = "The full resync pass this checkpoint belongs to, if any."]
    pub full_pass: Option<FullPass>,
}

impl LiquidCheckpoint {
    #[doc = "Starts an empty checkpoint for `connection_id` on the Liquid `network`."]
    #[must_use]
    pub const fn new(connection_id: ConnectionId, network: String) -> Self {
        Self {
            connection_id,
            network,
            policy_asset: None,
            transactions: Vec::new(),
            opened_outputs: Vec::new(),
            headers: Vec::new(),
            connection_transactions: Vec::new(),
            removed_transactions: Vec::new(),
            watched_scripts: Vec::new(),
            cursors: Vec::new(),
            frontier: None,
            completion: None,
            full_pass: None,
        }
    }
}

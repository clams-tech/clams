#![doc = r" The Bitcoin chain checkpoint value and its size bounds."]

use bitcoin::{Network, Txid};
use clams_ledger::ConnectionId;

use super::full_pass::FullPass;

#[doc = "Maximum rows of any one kind in a single chain checkpoint."]
#[doc = "Sources split larger rounds of work across several checkpoints."]
pub const MAX_CHECKPOINT_ITEMS: usize = 100_000;

#[doc = "Maximum size in bytes of one prevout script or provider change key."]
pub const MAX_SCRIPT_BYTES: usize = 10_000;

#[doc = "Maximum descriptor members tracked by one scan frontier."]
pub const MAX_FRONTIER_MEMBERS: usize = 1_024;

#[doc = "Maximum size in bytes of one source cursor."]
pub const MAX_CURSOR_BYTES: usize = 65_536;

#[doc = "Exact size in bytes of a serialized Bitcoin block header."]
pub const BITCOIN_HEADER_BYTES: usize = 80;

#[doc = "One consensus transaction, shared by every connection on the network."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainTransaction {
    #[doc = "Identifier the provider reported for these bytes."]
    pub txid: Txid,
    #[doc = "Consensus bytes, witness included."]
    pub bytes: Vec<u8>,
}

#[doc = "Block coordinates for one height some connection touched."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainHeader {
    #[doc = "Block height."]
    pub height: u32,
    #[doc = "Block hash as the provider reported it."]
    pub hash: [u8; 32],
    #[doc = "Block time in Unix seconds."]
    pub time: u32,
    #[doc = "Consensus header bytes, absent when the provider supplied hash and time directly."]
    pub header: Option<Vec<u8>>,
}

#[doc = "An input's previous output as reported with its spending transaction."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainPrevout {
    #[doc = "Transaction that created the output."]
    pub txid: Txid,
    #[doc = "Output index."]
    pub vout: u32,
    #[doc = "Output value in satoshis."]
    pub value: u64,
    #[doc = "Output script bytes."]
    pub script: Vec<u8>,
}

#[doc = "A confirmed transaction attached to a connection."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConnectionTransaction {
    #[doc = "Transaction identifier."]
    pub txid: Txid,
    #[doc = "Confirmation height."]
    pub height: u32,
}

#[doc = "One derived script a connection watches, with the provider's change key."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WatchedScript {
    #[doc = "Descriptor member the script belongs to."]
    pub member: u32,
    #[doc = "Derivation index inside the member."]
    pub index: u32,
    #[doc = "Provider script hash."]
    pub script_hash: [u8; 32],
    #[doc = "Raw scriptPubKey bytes, for ownership lookups by output script."]
    pub script: Vec<u8>,
    #[doc = "Provider change key; absent before the script was first queried."]
    pub status: Option<Vec<u8>>,
}

#[doc = "Resume point for one descriptor member."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrontierMember {
    #[doc = "Descriptor member."]
    pub member: u32,
    #[doc = "Next derivation index to query."]
    pub next_index: u32,
    #[doc = "Trailing unused indexes counted toward the gap limit."]
    pub unused_gap: u32,
}

#[doc = "Chain tip a scan observed."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChainTip {
    #[doc = "Tip height."]
    pub height: u32,
    #[doc = "Tip block hash."]
    pub hash: [u8; 32],
}

#[doc = "How much of the connection's history the archive covers."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Coverage {
    #[doc = "A cap or interruption ended the scan early."]
    Partial,
    #[doc = "The scan reached its natural end."]
    Complete,
}

impl Coverage {
    #[doc = "Stable lowercase name for output."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Partial => "partial",
            Self::Complete => "complete",
        }
    }

    pub(crate) const fn code(self) -> i64 {
        match self {
            Self::Partial => 1,
            Self::Complete => 2,
        }
    }

    pub(super) const fn from_code(code: i64) -> Option<Self> {
        match code {
            1 => Some(Self::Partial),
            2 => Some(Self::Complete),
            _ => None,
        }
    }
}

#[doc = "Why a scan stopped."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StopReason {
    #[doc = "The scan finished."]
    Completed,
    #[doc = "Every member satisfied its gap limit."]
    GapSatisfied,
    #[doc = "The scripts-per-sync cap was reached."]
    ScriptCap,
    #[doc = "The history-length cap was reached."]
    HistoryCap,
    #[doc = "The response-bytes cap was reached."]
    ResponseBytesCap,
    #[doc = "The wall-time cap was reached."]
    WallTimeCap,
    #[doc = "The sync failed or was cancelled."]
    Interrupted,
}

impl StopReason {
    #[doc = "Stable lowercase name with underscores for output."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::GapSatisfied => "gap_satisfied",
            Self::ScriptCap => "script_cap",
            Self::HistoryCap => "history_cap",
            Self::ResponseBytesCap => "response_bytes_cap",
            Self::WallTimeCap => "wall_time_cap",
            Self::Interrupted => "interrupted",
        }
    }

    pub(super) const fn code(self) -> i64 {
        match self {
            Self::Completed => 0,
            Self::GapSatisfied => 1,
            Self::ScriptCap => 2,
            Self::HistoryCap => 3,
            Self::ResponseBytesCap => 4,
            Self::WallTimeCap => 5,
            Self::Interrupted => 6,
        }
    }

    pub(super) const fn from_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::Completed),
            1 => Some(Self::GapSatisfied),
            2 => Some(Self::ScriptCap),
            3 => Some(Self::HistoryCap),
            4 => Some(Self::ResponseBytesCap),
            5 => Some(Self::WallTimeCap),
            6 => Some(Self::Interrupted),
            _ => None,
        }
    }
}

#[doc = "Where a connection's scan stands; members not listed keep their stored position."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontierUpdate {
    #[doc = "Per-member resume points."]
    pub members: Vec<FrontierMember>,
    #[doc = "Chain tip observed by the scan."]
    pub tip: Option<ChainTip>,
    #[doc = "Coverage after this checkpoint."]
    pub coverage: Coverage,
    #[doc = "Why the scan stopped."]
    pub stop_reason: StopReason,
}

#[doc = "Marks a scan as having reached a complete answer."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScanCompletion {
    #[doc = "Completion time in Unix seconds."]
    pub completed_at: u64,
}

#[doc = "A provider cursor for one stream, replaced wholesale at each checkpoint."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceCursor {
    #[doc = "Stream name, one to 64 bytes."]
    pub stream: String,
    #[doc = "Provider-specific cursor encoding."]
    pub cursor: Vec<u8>,
}

#[doc = "Everything one round of Bitcoin chain work commits at once."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChainCheckpoint {
    #[doc = "Connection the checkpoint belongs to."]
    pub connection_id: ConnectionId,
    #[doc = "Network all transactions, headers and prevouts belong to."]
    pub network: Network,
    #[doc = "Transactions to store once per network; existing ones are kept."]
    pub transactions: Vec<ChainTransaction>,
    #[doc = "Block coordinates to store or replace."]
    pub headers: Vec<ChainHeader>,
    #[doc = "Previous outputs reported with the transactions."]
    pub prevouts: Vec<ChainPrevout>,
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

impl ChainCheckpoint {
    #[doc = "Starts an empty checkpoint for `connection_id` on `network`."]
    #[must_use]
    pub const fn new(connection_id: ConnectionId, network: Network) -> Self {
        Self {
            connection_id,
            network,
            transactions: Vec::new(),
            headers: Vec::new(),
            prevouts: Vec::new(),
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

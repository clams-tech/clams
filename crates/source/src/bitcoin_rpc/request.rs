#![doc = "Bitcoin Core RPC request set."]
use bitcoin::{BlockHash, Script, Txid, hex::DisplayHex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;

#[doc = r" Read-only Bitcoin Core JSON-RPC methods used by confirmed-history fetch."]
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub enum Request {
    #[doc = r" Hash at a height via `getblockhash`."]
    GetBlockHash {
        #[doc = r" Requested block height."]
        height: u32,
    },
    #[doc = r" Raw header hex via `getblockheader` with `verbose=false`."]
    GetBlockHeader {
        #[doc = r" Expected header hash."]
        hash: BlockHash,
    },
    #[doc = r" Header height via `getblockheader` with `verbose=true`."]
    GetBlockHeaderInfo {
        #[doc = r" Expected header hash."]
        hash: BlockHash,
    },
    #[doc = r" Blocks whose basic filters match the requested scripts via `scanblocks`."]
    ScanBlocks {
        #[doc = r" Scan objects: `raw(hex)` strings or `{desc, range}` objects."]
        objects: Vec<Value>,
        #[doc = r" Inclusive start height."]
        start_height: u32,
        #[doc = r" Inclusive stop height."]
        stop_height: u32,
    },
    #[doc = r" Block with decoded transactions and spent outputs via `getblock` with verbosity `3`."]
    GetBlockVerbose {
        #[doc = r" Block hash."]
        hash: BlockHash,
    },
    #[doc = r" Full consensus block hex via `getblock` with verbosity `0`."]
    GetBlock {
        #[doc = r" Expected block hash."]
        hash: BlockHash,
    },
    #[doc = r" Full consensus transaction hex via `getrawtransaction`."]
    GetRawTransaction {
        #[doc = r" Expected transaction identifier."]
        txid: Txid,
    },
    #[doc = r" Chain name and best-chain tip via `getblockchaininfo`."]
    GetBlockchainInfo,
    #[doc = r" Basic block-filter index readiness via `getindexinfo`."]
    GetBlockFilterIndexInfo,
    #[doc = r" Transaction, its containing block and its spent outputs via"]
    #[doc = r" `getrawtransaction` with verbosity `2`."]
    #[doc = r""]
    #[doc = r" Naming the containing block lets a node without `-txindex` answer for a"]
    #[doc = r" confirmed transaction."]
    GetTransactionDetail {
        #[doc = r" Expected transaction identifier."]
        txid: Txid,
        #[doc = r" Containing block, when known."]
        block: Option<BlockHash>,
    },
}

impl Request {
    #[doc = r" JSON-RPC method name."]
    #[must_use]
    pub const fn method(&self) -> &'static str {
        match self {
            Self::GetBlockHash { .. } => "getblockhash",
            Self::GetBlockHeader { .. } | Self::GetBlockHeaderInfo { .. } => "getblockheader",
            Self::ScanBlocks { .. } => "scanblocks",
            Self::GetBlock { .. } | Self::GetBlockVerbose { .. } => "getblock",
            Self::GetRawTransaction { .. } | Self::GetTransactionDetail { .. } => {
                "getrawtransaction"
            }
            Self::GetBlockchainInfo => "getblockchaininfo",
            Self::GetBlockFilterIndexInfo => "getindexinfo",
        }
    }

    #[doc = r" JSON-RPC params array for one call."]
    #[must_use]
    pub fn params(&self) -> Value {
        match self {
            Self::GetBlockHash { height } => json!([height]),
            Self::GetBlockchainInfo => json!([]),
            Self::GetBlockFilterIndexInfo => json!(["basic block filter index"]),
            Self::GetBlockHeader { hash } => json!([hash.to_string(), false]),
            Self::GetBlockHeaderInfo { hash } => json!([hash.to_string(), true]),
            Self::ScanBlocks {
                objects,
                start_height,
                stop_height,
            } => json!([
                "start",
                objects,
                start_height,
                stop_height,
                "basic",
                { "filter_false_positives": true }
            ]),
            Self::GetBlock { hash } => json!([hash.to_string(), 0]),
            Self::GetBlockVerbose { hash } => json!([hash.to_string(), 3]),
            Self::GetRawTransaction { txid } => json!([txid.to_string(), false]),
            Self::GetTransactionDetail { txid, block: None } => json!([txid.to_string(), 2]),
            Self::GetTransactionDetail {
                txid,
                block: Some(block),
            } => json!([txid.to_string(), 2, block.to_string()]),
        }
    }

    #[doc = r#" Durable work key for one exact request. Seal overrides this with `"seal"`."#]
    #[must_use]
    pub fn work_key(&self) -> String {
        match self {
            Self::GetBlockHash { height } => format!("{}:{height}", self.method()),
            Self::GetBlockchainInfo | Self::GetBlockFilterIndexInfo => self.method().to_owned(),
            Self::GetBlockHeader { hash } | Self::GetBlock { hash } => {
                format!("{}:{hash}", self.method())
            }
            Self::GetBlockHeaderInfo { hash } => format!("{}-info:{hash}", self.method()),
            Self::GetBlockVerbose { hash } => format!("{}-verbose:{hash}", self.method()),
            Self::ScanBlocks {
                start_height,
                stop_height,
                ..
            } => format!("{}:{start_height}:{stop_height}", self.method()),
            Self::GetRawTransaction { txid } => format!("{}:{txid}", self.method()),
            Self::GetTransactionDetail { txid, .. } => {
                format!("{}-detail:{txid}", self.method())
            }
        }
    }

    #[doc = r" Builds `raw(hex)` scan objects for explicit scriptPubKeys."]
    #[must_use]
    pub fn scan_objects(scripts: &[&Script]) -> Vec<Value> {
        scripts
            .iter()
            .map(|script| Value::String(format!("raw({})", script.as_bytes().as_hex())))
            .collect()
    }

    #[doc = r" Builds a `{desc, range}` scan object for the indexes `start..end` of a ranged descriptor."]
    #[doc = r""]
    #[doc = r" Bitcoin Core derives the scripts itself; `end` is exclusive here and inclusive on the wire."]
    #[must_use]
    pub fn ranged_scan_object(descriptor: &str, start: u32, end: u32) -> Value {
        json!({ "desc": descriptor, "range": [start, end.saturating_sub(1).max(start)] })
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.method())
    }
}

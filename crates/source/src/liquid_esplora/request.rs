#![doc = "Liquid Esplora requests."]
pub use crate::esplora::ScriptHash;
use crate::esplora::{ScriptHashOrder, script_hash_hex};
use elements::Txid;
use serde::{Deserialize, Serialize};
use std::fmt;

#[doc = r" Closed read-only requests supported by Liquid confirmed-history fetch."]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    #[doc = r" Current Liquid tip block hash."]
    TipHash,
    #[doc = r" Current Liquid tip height."]
    TipHeight,
    #[doc = r" Liquid block hash at a height."]
    BlockHash {
        #[doc = r" Requested block height."]
        height: u32,
    },
    #[doc = r" Confirmed-only script history, up to 25 entries."]
    ScriptHistory {
        #[doc = r" Script lookup identifier."]
        script_hash: ScriptHash,
        #[doc = r" Previous page's final native txid, absent on the first page."]
        last_seen: Option<Txid>,
    },
    #[doc = r" Confirmed activity counts via `/scripthash/{hash}`."]
    ScriptStats {
        #[doc = r" Script lookup identifier."]
        script_hash: ScriptHash,
    },
    #[doc = "Confirmation coordinates for one Elements transaction."]
    TransactionStatus {
        #[doc = "Requested native transaction identifier."]
        txid: Txid,
    },
    #[doc = r" Binary Elements consensus transaction, including witness."]
    Transaction {
        #[doc = r" Expected native Elements transaction identifier."]
        txid: Txid,
    },
}

impl Request {
    #[doc = r" Safe relative GET path beginning with `/` and containing no arbitrary text."]
    #[must_use]
    pub fn path(&self) -> String {
        match self {
            Self::TipHash => "/blocks/tip/hash".to_owned(),
            Self::TipHeight => "/blocks/tip/height".to_owned(),
            Self::ScriptStats { script_hash } => {
                format!(
                    "/scripthash/{}",
                    script_hash_hex(script_hash, ScriptHashOrder::Canonical)
                )
            }
            Self::BlockHash { height } => format!("/block-height/{height}"),
            Self::ScriptHistory {
                script_hash,
                last_seen,
            } => {
                let hex = script_hash_hex(script_hash, ScriptHashOrder::Canonical);
                let base = format!("/scripthash/{hex}/txs/chain");
                match last_seen {
                    Some(txid) => format!("{base}/{txid}"),
                    None => base,
                }
            }
            Self::TransactionStatus { txid } => format!("/tx/{txid}/status"),
            Self::Transaction { txid } => format!("/tx/{txid}/raw"),
        }
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::TipHash => "TipHash",
            Self::TipHeight => "TipHeight",
            Self::ScriptStats { .. } => "ScriptStats",
            Self::BlockHash { .. } => "BlockHash",
            Self::ScriptHistory { .. } => "ScriptHistory",
            Self::TransactionStatus { .. } => "TransactionStatus",
            Self::Transaction { .. } => "Transaction",
        };
        f.debug_struct(kind).finish_non_exhaustive()
    }
}

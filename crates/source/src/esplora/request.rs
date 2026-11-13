#![doc = "Esplora requests and script hash ordering."]
use bitcoin::{BlockHash, Script, ScriptBuf, Txid, hex::DisplayHex};
use serde::{Deserialize, Serialize};
use std::fmt;

#[doc = r" Byte order selected by [`script_hash_hex`]."]
#[doc = r""]
#[doc = r" Bitcoin Esplora and Liquid Esplora both pass [`ScriptHashOrder::Canonical`]"]
#[doc = r" for the REST `/scripthash/{hex}` path. Electrum passes"]
#[doc = r" [`ScriptHashOrder::Reversed`]."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptHashOrder {
    #[doc = r" Canonical SHA256 digest order (electrs `compute_script_hash`)."]
    Canonical,
    #[doc = r" Reversed digest order used by Electrum `blockchain.scripthash.*`."]
    Reversed,
}

#[doc = r" SHA256 of a script, stored in canonical (forward-order) digest bytes."]
#[doc = r""]
#[doc = r" The digest is the single SHA256 of the script's full serialization, in the"]
#[doc = r" order produced by the hash algorithm (electrs `compute_script_hash`)."]
#[doc = r" [`script_hash_hex`] is the only renderer of that digest: canonical order is"]
#[doc = r" 64 hexadecimal characters and is the byte-reverse of Bitcoin's usual"]
#[doc = r" double-SHA256 `txid`/`blockhash` display convention."]
#[doc = r""]
#[doc = r" New-index Esplora serves the two script-history surfaces with *opposite*"]
#[doc = r" byte orders for this same digest: the REST `/scripthash/{hex}` endpoint"]
#[doc = r" wants the canonical order, while the Electrum `blockchain.scripthash.*`"]
#[doc = r" methods parse the parameter as a double-SHA256 hash and therefore want"]
#[doc = r" [`ScriptHashOrder::Reversed`]."]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ScriptHash([u8; 32]);

#[doc = r" Script bytes hashed by [`ScriptHash::from_script`]."]
pub trait ScriptHashSource {
    #[doc = r" Consensus script serialization, without a transaction witness."]
    fn script_hash_bytes(&self) -> &[u8];
}

impl ScriptHashSource for Script {
    fn script_hash_bytes(&self) -> &[u8] {
        self.as_bytes()
    }
}

impl ScriptHashSource for ScriptBuf {
    fn script_hash_bytes(&self) -> &[u8] {
        self.as_bytes()
    }
}

#[cfg(feature = "liquid")]
impl ScriptHashSource for elements::Script {
    fn script_hash_bytes(&self) -> &[u8] {
        self.as_bytes()
    }
}

#[doc = r" Renders a script hash as 64 hexadecimal characters in one byte order."]
#[doc = r""]
#[doc = r" Bitcoin Esplora and Liquid Esplora both call this with"]
#[doc = r" [`ScriptHashOrder::Canonical`]. That order is the Esplora REST contract."]
#[must_use]
pub fn script_hash_hex(script_hash: &ScriptHash, order: ScriptHashOrder) -> String {
    let mut bytes = script_hash.0;
    if order == ScriptHashOrder::Reversed {
        bytes.reverse();
    }
    format!("{}", bytes.as_hex())
}

impl ScriptHash {
    #[doc = r" Derives the provider lookup identifier without asserting ownership."]
    #[must_use]
    pub fn from_script(script: &(impl ScriptHashSource + ?Sized)) -> Self {
        Self(crate::script_hash::canonical_sha256(
            script.script_hash_bytes(),
        ))
    }

    #[doc = r" Parses a 64-character hexadecimal script hash in canonical byte order."]
    #[must_use]
    pub fn from_hex(value: &str) -> Option<Self> {
        crate::bytes32::decode_hex(value).map(Self)
    }

    #[doc = r" Canonical digest bytes, for callers that need the raw 32-byte value."]
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    #[doc = r" Reversed-order hexadecimal form required by Electrum `blockchain.scripthash.*`."]
    #[must_use]
    pub fn to_reversed_hex(&self) -> String {
        script_hash_hex(self, ScriptHashOrder::Reversed)
    }
}
impl fmt::Display for ScriptHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&script_hash_hex(self, ScriptHashOrder::Canonical))
    }
}
#[doc = r" Read-only requests supported by the confirmed-history fetch contract."]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    #[doc = r" Current tip hash."]
    TipHash,
    #[doc = r" Current tip height."]
    TipHeight,
    #[doc = r" Hash at a height."]
    BlockHash {
        #[doc = r" Requested block height."]
        height: u32,
    },
    #[doc = r" Raw hexadecimal block header."]
    BlockHeader {
        #[doc = r" Expected header hash."]
        hash: BlockHash,
    },
    #[doc = r" Provider best-chain status."]
    BlockStatus {
        #[doc = r" Requested block hash."]
        hash: BlockHash,
    },
    #[doc = r" Confirmed-only script history, up to 25 entries."]
    ScriptHistory {
        #[doc = r" Script lookup identifier."]
        script_hash: ScriptHash,
        #[doc = r" Previous page's final transaction, absent on the first page."]
        last_seen: Option<Txid>,
    },
    #[doc = r" Confirmed activity fingerprint via `/scripthash/{hash}`."]
    ScriptStats {
        #[doc = r" Script lookup identifier."]
        script_hash: ScriptHash,
    },
    #[doc = r" Binary consensus transaction, including witness."]
    Transaction {
        #[doc = r" Expected transaction identifier."]
        txid: Txid,
    },
    #[doc = r" Provider transaction object with its status and spent outputs."]
    TransactionDetail {
        #[doc = r" Requested transaction identifier."]
        txid: Txid,
    },
}
impl Request {
    #[doc = r" Relative API path beginning with `/`; never contains arbitrary user text."]
    #[must_use]
    pub fn path(&self) -> String {
        match self {
            Self::TipHash => "/blocks/tip/hash".to_owned(),
            Self::TipHeight => "/blocks/tip/height".to_owned(),
            Self::BlockHash { height } => format!("/block-height/{height}"),
            Self::BlockHeader { hash } => format!("/block/{hash}/header"),
            Self::BlockStatus { hash } => format!("/block/{hash}/status"),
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
            Self::ScriptStats { script_hash } => {
                let hex = script_hash_hex(script_hash, ScriptHashOrder::Canonical);
                format!("/scripthash/{hex}")
            }
            Self::Transaction { txid } => format!("/tx/{txid}/raw"),
            Self::TransactionDetail { txid } => format!("/tx/{txid}"),
        }
    }
}

impl fmt::Debug for ScriptHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ScriptHash([redacted])")
    }
}
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::TipHash => "TipHash",
            Self::TipHeight => "TipHeight",
            Self::BlockHash { .. } => "BlockHash",
            Self::BlockHeader { .. } => "BlockHeader",
            Self::BlockStatus { .. } => "BlockStatus",
            Self::ScriptHistory { .. } => "ScriptHistory",
            Self::ScriptStats { .. } => "ScriptStats",
            Self::Transaction { .. } => "Transaction",
            Self::TransactionDetail { .. } => "TransactionDetail",
        };
        f.debug_struct(kind).finish_non_exhaustive()
    }
}

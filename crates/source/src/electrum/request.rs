#![doc = "Electrum read-only requests."]
use bitcoin::Txid;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

pub use crate::esplora::ScriptHash;

#[doc = r" Maximum confirmed-history entries accepted from one Electrum script query."]
pub const MAX_SCRIPT_HISTORY_ENTRIES: usize = 10_000;

#[doc = r" Read-only Electrum JSON-RPC methods used by confirmed-history fetch."]
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub enum Request {
    #[doc = r" Current tip header via `blockchain.headers.subscribe`."]
    HeadersSubscribe,
    #[doc = r" Raw header at a height via `blockchain.block.header`."]
    BlockHeader {
        #[doc = r" Requested block height."]
        height: u32,
    },
    #[doc = r" Confirmed and mempool history via `blockchain.scripthash.get_history`."]
    ScriptHistory {
        #[doc = r" SHA256 script identifier (serialized reversed for Electrum)."]
        script_hash: ScriptHash,
    },
    #[doc = r" Current history fingerprint via `blockchain.scripthash.subscribe`."]
    ScriptSubscribe {
        #[doc = r" Reversed SHA256 script identifier."]
        script_hash: ScriptHash,
    },
    #[doc = r" Raw transaction hex via `blockchain.transaction.get`."]
    Transaction {
        #[doc = r" Expected transaction identifier."]
        txid: Txid,
    },
}

impl Request {
    #[doc = r" JSON-RPC method name."]
    #[must_use]
    pub const fn method(&self) -> &'static str {
        super::rpc::Method::for_request(self).as_str()
    }

    #[doc = r" JSON-RPC params array for one call."]
    #[must_use]
    pub fn params(&self) -> Value {
        super::rpc::params(self.key_parts())
    }

    fn key_parts(&self) -> super::rpc::KeyParts {
        use super::rpc::KeyParts;

        match self {
            Self::HeadersSubscribe => KeyParts::None,
            Self::BlockHeader { height } => KeyParts::Height(*height),
            Self::ScriptHistory { script_hash } | Self::ScriptSubscribe { script_hash } => {
                KeyParts::Identifier(script_hash.to_reversed_hex())
            }
            Self::Transaction { txid } => KeyParts::Transaction(txid.to_string()),
        }
    }

    #[doc = r" Newline-delimited JSON-RPC request body. The numeric id is always `1`."]
    #[must_use]
    pub fn rpc_line(&self) -> String {
        self.rpc_line_with_id(super::rpc::RPC_ID)
    }

    #[doc = r" Newline-delimited JSON-RPC request body with an explicit numeric id."]
    #[doc = r""]
    #[doc = r" Pipelined batches assign distinct ids so responses can be matched if the"]
    #[doc = r" server reorders them."]
    #[must_use]
    pub fn rpc_line_with_id(&self, id: u64) -> String {
        super::rpc::rpc_line(super::rpc::Method::for_request(self), self.params(), id)
    }

    #[doc = r#" Durable work key for one exact request. Seal overrides this with `"seal"`."#]
    #[must_use]
    pub fn work_key(&self) -> String {
        super::rpc::work_key(super::rpc::Method::for_request(self), self.key_parts())
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.method())
    }
}

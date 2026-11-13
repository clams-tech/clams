#![doc = "Liquid Electrum requests."]
use super::DecodeError;
use crate::electrum::rpc::{self, KeyParts, Method};
use elements::Txid;
use serde_json::Value;
use std::fmt;

#[doc = r" Closed read-only native Liquid Electrum methods."]
#[derive(Clone, Eq, PartialEq)]
pub enum Request {
    #[doc = r" Current tip header via `blockchain.headers.subscribe`."]
    HeadersSubscribe,
    #[doc = r" Raw native header at a height via `blockchain.block.header`."]
    BlockHeader {
        #[doc = r" Requested Elements block height."]
        height: u32,
    },
    #[doc = r" Native script history via `blockchain.scripthash.get_history`."]
    ScriptHistory {
        #[doc = r" Native script lookup digest."]
        script_hash: crate::liquid_esplora::ScriptHash,
    },
    #[doc = r" Raw Elements transaction via `blockchain.transaction.get`."]
    Transaction {
        #[doc = r" Expected native transaction id."]
        txid: Txid,
    },
}

impl Request {
    #[doc = r" JSON-RPC method token owned by the shared Electrum request vocabulary."]
    #[must_use]
    pub const fn method(&self) -> &'static str {
        Method::for_liquid_request(self).as_str()
    }

    #[doc = r" JSON-RPC parameter array for this exact request."]
    #[must_use]
    pub fn params(&self) -> Value {
        rpc::params(self.key_parts())
    }

    #[doc = r" Newline-delimited request using the shared default numeric id `1`."]
    #[must_use]
    pub fn rpc_line(&self) -> String {
        self.rpc_line_with_id(rpc::RPC_ID)
    }

    #[doc = r" Newline-delimited request with an explicit numeric response id."]
    #[must_use]
    pub fn rpc_line_with_id(&self, id: u64) -> String {
        rpc::rpc_line(Method::for_liquid_request(self), self.params(), id)
    }

    #[doc = r" Durable work key using the shared Bitcoin/Liquid formatter."]
    #[must_use]
    pub fn work_key(&self) -> String {
        rpc::work_key(Method::for_liquid_request(self), self.key_parts())
    }

    fn key_parts(&self) -> KeyParts {
        match self {
            Self::HeadersSubscribe => KeyParts::None,
            Self::BlockHeader { height } => KeyParts::Height(*height),
            Self::ScriptHistory { script_hash } => {
                KeyParts::Identifier(script_hash.to_reversed_hex())
            }
            Self::Transaction { txid } => KeyParts::Transaction(txid.to_string()),
        }
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::HeadersSubscribe => "HeadersSubscribe",
            Self::BlockHeader { .. } => "BlockHeader",
            Self::ScriptHistory { .. } => "ScriptHistory",
            Self::Transaction { .. } => "Transaction",
        };
        f.debug_struct(kind).finish_non_exhaustive()
    }
}

impl From<crate::electrum::DecodeError> for DecodeError {
    fn from(error: crate::electrum::DecodeError) -> Self {
        match error {
            crate::electrum::DecodeError::PayloadTooLarge => Self::PayloadTooLarge,
            crate::electrum::DecodeError::HistoryTooLarge => Self::HistoryTooLarge,
            crate::electrum::DecodeError::InvalidJson(cause) => Self::InvalidJson(cause),
            crate::electrum::DecodeError::InvalidField(cause) => Self::InvalidField(cause),
            crate::electrum::DecodeError::InvalidConsensus(cause) => Self::InvalidConsensus(cause),
        }
    }
}

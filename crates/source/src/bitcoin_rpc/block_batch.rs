#![doc = r" Decoding of batched Bitcoin Core replies: id-ordered splitting and verbosity-3 blocks."]
use super::DecodeError;
use crate::Cause;
use bitcoin::{BlockHash, Txid, hex::FromHex};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::value::RawValue;

#[doc = r" One block transaction with the facts the wallet needs to match it."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockTransaction {
    #[doc = r" Transaction identifier as Bitcoin Core reported it."]
    pub txid: Txid,
    #[doc = r" Consensus bytes, witness included."]
    pub bytes: Vec<u8>,
    #[doc = r" Script of every output."]
    pub output_scripts: Vec<Vec<u8>>,
    #[doc = r" Script of every spent output Bitcoin Core reported, empty for a coinbase."]
    pub spent_scripts: Vec<Vec<u8>>,
}

#[doc = r" A block as `getblock` verbosity 3 reports it."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerboseBlock {
    #[doc = r" Block hash."]
    pub hash: BlockHash,
    #[doc = r" Block height."]
    pub height: u32,
    #[doc = r" Block header time in Unix seconds."]
    pub time: u32,
    #[doc = r" Transactions in block order."]
    pub transactions: Vec<BlockTransaction>,
}

#[derive(Deserialize)]
struct Envelope<T> {
    id: u64,
    result: Option<T>,
    error: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct IdOnly {
    id: u64,
}

#[derive(Deserialize)]
struct BlockJson {
    hash: String,
    height: u32,
    time: u32,
    tx: Vec<TransactionJson>,
}

#[derive(Deserialize)]
struct TransactionJson {
    txid: String,
    hex: String,
    #[serde(default)]
    vin: Vec<InputJson>,
    vout: Vec<OutputJson>,
}

#[derive(Deserialize)]
struct InputJson {
    prevout: Option<OutputJson>,
}

#[derive(Deserialize)]
struct OutputJson {
    #[serde(rename = "scriptPubKey")]
    script_pub_key: ScriptJson,
}

#[derive(Deserialize)]
struct ScriptJson {
    hex: String,
}

fn json(error: serde_json::Error) -> DecodeError {
    DecodeError::InvalidJson(Cause::from(error))
}

fn hex_bytes(text: &str) -> Result<Vec<u8>, DecodeError> {
    Vec::from_hex(text).map_err(|error| DecodeError::InvalidField(Cause::from(error)))
}

fn slot<T>(slots: &mut [Option<T>], id: u64, value: T) -> Result<(), DecodeError> {
    let index =
        usize::try_from(id).map_err(|error| DecodeError::InvalidJson(Cause::from(error)))?;
    match slots.get_mut(index) {
        Some(entry @ None) => {
            *entry = Some(value);
            Ok(())
        }
        Some(Some(_)) | None => Err(DecodeError::InvalidJson(Cause::Rejected)),
    }
}

fn filled<T>(slots: Vec<Option<T>>) -> Result<Vec<T>, DecodeError> {
    slots
        .into_iter()
        .map(|entry| entry.ok_or(DecodeError::InvalidJson(Cause::Rejected)))
        .collect()
}

#[doc = r" Splits a JSON-RPC batch reply into one envelope per request, in request order."]
#[doc = r""]
#[doc = r" Each returned body is a single `{result, error, id}` object ready for"]
#[doc = r" [`super::decode_response`]. Ids are the request indexes the client sent."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a reply that is not an array of `expected` distinct, in-range ids."]
pub fn split_batch(body: &[u8], expected: usize) -> Result<Vec<Vec<u8>>, DecodeError> {
    let items: Vec<Box<RawValue>> = serde_json::from_slice(body).map_err(json)?;
    let mut slots: Vec<Option<Vec<u8>>> = vec![None; expected];
    for item in items {
        let IdOnly { id } = serde_json::from_str(item.get()).map_err(json)?;
        slot(&mut slots, id, item.get().as_bytes().to_vec())?;
    }
    filled(slots)
}

fn block(json: &BlockJson) -> Result<VerboseBlock, DecodeError> {
    let hash = json
        .hash
        .parse()
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    let transactions = json
        .tx
        .iter()
        .map(transaction)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(VerboseBlock {
        hash,
        height: json.height,
        time: json.time,
        transactions,
    })
}

fn transaction(json: &TransactionJson) -> Result<BlockTransaction, DecodeError> {
    let txid = json
        .txid
        .parse()
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    let output_scripts = json
        .vout
        .iter()
        .map(|output| hex_bytes(&output.script_pub_key.hex))
        .collect::<Result<Vec<_>, _>>()?;
    let spent_scripts = json
        .vin
        .iter()
        .filter_map(|input| input.prevout.as_ref())
        .map(|prevout| hex_bytes(&prevout.script_pub_key.hex))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(BlockTransaction {
        txid,
        bytes: hex_bytes(&json.hex)?,
        output_scripts,
        spent_scripts,
    })
}

#[doc = r" Decodes a batched `getblock` verbosity 3 reply into blocks in request order."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects malformed JSON, a JSON-RPC error on any block, a missing or repeated id, and"]
#[doc = r" malformed hexadecimal fields."]
pub fn decode_block_batch(body: &[u8], expected: usize) -> Result<Vec<VerboseBlock>, DecodeError> {
    let items: Vec<Envelope<BlockJson>> = serde_json::from_slice(body).map_err(json)?;
    let mut slots: Vec<Option<VerboseBlock>> = (0..expected).map(|_| None).collect();
    for item in items {
        if item.error.is_some() {
            return Err(DecodeError::RpcError);
        }
        let result = item
            .result
            .ok_or(DecodeError::InvalidJson(Cause::Rejected))?;
        slot(&mut slots, item.id, block(&result)?)?;
    }
    filled(slots)
}

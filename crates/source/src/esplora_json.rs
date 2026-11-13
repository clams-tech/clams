#![doc = "JSON response shapes and faults for Esplora endpoints."]
use crate::{Cause, esplora::MAX_SCRIPT_HISTORY_PAGE_ENTRIES, native_json::Unique};
use serde::de::{Deserialize, Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde_json::{Value, value::RawValue};
use std::{collections::BTreeSet, fmt, str::FromStr};

#[doc = r" JSON-level failure shared by the Esplora-lineage decoders."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Fault {
    #[doc = r" The bytes are not unique-key JSON of the expected top-level shape."]
    Json(Cause),
    #[doc = r" A field is missing, malformed or contradictory."]
    Field(Cause),
}

#[doc = r" Transaction confirmation claim before it is bound to a network's hash type."]
pub(crate) struct Status<H> {
    pub confirmed: bool,
    pub block_height: Option<u32>,
    pub block_hash: Option<H>,
    pub block_time: Option<u64>,
}

#[doc = r" Block status claim before it is bound to a network's hash type."]
pub(crate) struct BlockStatus<H> {
    pub in_best_chain: bool,
    pub height: Option<u32>,
    pub next_best: Option<H>,
}

#[doc = r" One confirmed script-history row with its decoded object and original bytes."]
pub(crate) struct HistoryRow<T, H> {
    pub txid: T,
    pub status: Status<H>,
    pub value: Value,
    pub original: Vec<u8>,
}

#[doc = r" One input's previous outpoint and the provider's `prevout` object for it."]
pub(crate) struct Prevout<'a, T> {
    pub txid: T,
    pub vout: u32,
    pub output: &'a Value,
}

#[doc = r" Parses a complete body as a JSON object with unique keys."]
pub(crate) fn object(bytes: &[u8]) -> Result<Value, Fault> {
    crate::native_json::object(bytes)
        .map(Value::Object)
        .map_err(Fault::Json)
}

fn utf8(bytes: &[u8]) -> Result<&str, Fault> {
    std::str::from_utf8(bytes).map_err(|error| Fault::Field(Cause::from(error)))
}

#[doc = r" Parses a complete body as one UTF-8 hash."]
pub(crate) fn hash<H: FromStr>(bytes: &[u8]) -> Result<H, Fault>
where
    Cause: From<H::Err>,
{
    utf8(bytes)?
        .parse()
        .map_err(|error| Fault::Field(Cause::from(error)))
}

#[doc = r" Parses a complete body as one unsigned decimal height without sign, padding or prefix."]
pub(crate) fn tip_height(bytes: &[u8]) -> Result<u32, Fault> {
    let text = utf8(bytes)?;
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Fault::Field(Cause::Rejected));
    }
    text.parse()
        .map_err(|error| Fault::Field(Cause::from(error)))
}

#[doc = r" Reads a required field."]
pub(crate) fn required<'a>(value: &'a Value, key: &str) -> Result<&'a Value, Fault> {
    value.get(key).ok_or(Fault::Field(Cause::Rejected))
}

fn required_bool(value: &Value, key: &str) -> Result<bool, Fault> {
    required(value, key)?
        .as_bool()
        .ok_or(Fault::Field(Cause::Rejected))
}

#[doc = r" Reads one optional JSON field. Servers in the Esplora lineage emit an"]
#[doc = r" explicit `null` for absent optional status fields, so `null` decodes to"]
#[doc = r" `None` while any other malformed value remains an error."]
fn optional<T>(
    value: &Value,
    key: &str,
    parse: impl FnOnce(&Value) -> Result<T, Cause>,
) -> Result<Option<T>, Fault> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(field) => parse(field).map(Some).map_err(Fault::Field),
    }
}

fn unsigned(value: &Value) -> Result<u64, Cause> {
    value.as_u64().ok_or(Cause::Rejected)
}

fn height(value: &Value) -> Result<u32, Cause> {
    Ok(u32::try_from(unsigned(value)?)?)
}

fn parsed<H: FromStr>(value: &Value) -> Result<H, Cause>
where
    Cause: From<H::Err>,
{
    Ok(value.as_str().ok_or(Cause::Rejected)?.parse()?)
}

#[doc = r" Decodes a transaction status object."]
pub(crate) fn status<H: FromStr>(value: &Value) -> Result<Status<H>, Fault>
where
    Cause: From<H::Err>,
{
    let confirmed = required_bool(value, "confirmed")?;
    let block_height = optional(value, "block_height", height)?;
    let block_hash = optional(value, "block_hash", parsed)?;
    let block_time = optional(value, "block_time", unsigned)?;
    if !confirmed && (block_height.is_some() || block_hash.is_some() || block_time.is_some()) {
        return Err(Fault::Field(Cause::Rejected));
    }
    Ok(Status {
        confirmed,
        block_height,
        block_hash,
        block_time,
    })
}

#[doc = r" Decodes a block status object."]
pub(crate) fn block_status<H: FromStr>(value: &Value) -> Result<BlockStatus<H>, Fault>
where
    Cause: From<H::Err>,
{
    let in_best_chain = required_bool(value, "in_best_chain")?;
    let block_height = optional(value, "height", height)?;
    let next_best = optional(value, "next_best", parsed)?;
    if !in_best_chain && next_best.is_some() {
        return Err(Fault::Field(Cause::Rejected));
    }
    Ok(BlockStatus {
        in_best_chain,
        height: block_height,
        next_best,
    })
}

#[doc = r" Decodes a bounded script-history page of unique confirmed rows, keeping each row's"]
#[doc = r" decoded object and exact original bytes."]
pub(crate) fn history_rows<T, H>(
    bytes: &[u8],
    last_seen: Option<&T>,
) -> Result<Option<Vec<HistoryRow<T, H>>>, Fault>
where
    T: FromStr + Ord + Copy,
    H: FromStr,
    Cause: From<T::Err> + From<H::Err>,
{
    let page =
        serde_json::from_slice::<Page>(bytes).map_err(|error| Fault::Json(Cause::from(error)))?;
    if page.too_large {
        return Ok(None);
    }
    let mut seen = BTreeSet::new();
    page.values
        .iter()
        .map(|raw| {
            let value = unique(raw)?;
            let txid = parsed::<T>(required(&value, "txid")?).map_err(Fault::Field)?;
            let status = status(required(&value, "status")?)?;
            if !status.confirmed || !seen.insert(txid) || last_seen == Some(&txid) {
                return Err(Fault::Field(Cause::Rejected));
            }
            Ok(HistoryRow {
                txid,
                status,
                value,
                original: raw.get().as_bytes().to_vec(),
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

#[doc = r" Decodes each ordinary input's previous outpoint and `prevout` object, in"]
#[doc = r" input order, from an Esplora transaction object. Coinbase inputs and Liquid"]
#[doc = r" peg-in inputs, which spend no output of this chain, are skipped."]
#[doc = r""]
#[doc = r" Returns `None` when the provider omitted the inputs or any ordinary input's"]
#[doc = r" prevout."]
pub(crate) fn prevouts<T: FromStr>(
    transaction: &Value,
) -> Result<Option<Vec<Prevout<'_, T>>>, Fault>
where
    Cause: From<T::Err>,
{
    let Some(inputs) = transaction.get("vin") else {
        return Ok(None);
    };
    let inputs = inputs.as_array().ok_or(Fault::Field(Cause::Rejected))?;
    let mut prevouts = Vec::with_capacity(inputs.len());
    for input in inputs {
        if required_bool(input, "is_coinbase")?
            || optional(input, "is_pegin", |field| {
                field.as_bool().ok_or(Cause::Rejected)
            })? == Some(true)
        {
            continue;
        }
        let output = match input.get("prevout") {
            None | Some(Value::Null) => return Ok(None),
            Some(output) => output,
        };
        prevouts.push(Prevout {
            txid: parsed(required(input, "txid")?).map_err(Fault::Field)?,
            vout: height(required(input, "vout")?).map_err(Fault::Field)?,
            output,
        });
    }
    Ok(Some(prevouts))
}

#[doc = r" Decodes a prevout's `scriptpubkey` hexadecimal bytes."]
pub(crate) fn script_pubkey(output: &Value) -> Result<Vec<u8>, Fault> {
    let text = required(output, "scriptpubkey")?
        .as_str()
        .ok_or(Fault::Field(Cause::Rejected))?;
    <Vec<u8> as bitcoin::hex::FromHex>::from_hex(text)
        .map_err(|error| Fault::Field(Cause::from(error)))
}

#[doc = r" Decodes a prevout's explicit `value`; a confidential Liquid prevout has none."]
pub(crate) fn explicit_value(output: &Value) -> Result<Option<u64>, Fault> {
    optional(output, "value", unsigned)
}

#[doc = r" Decodes an optional hexadecimal field, such as a Liquid prevout commitment."]
#[cfg(feature = "liquid")]
pub(crate) fn optional_hex(output: &Value, key: &str) -> Result<Option<Vec<u8>>, Fault> {
    optional(output, key, |field| {
        let text = field.as_str().ok_or(Cause::Rejected)?;
        Ok(<Vec<u8> as bitcoin::hex::FromHex>::from_hex(text)?)
    })
}

#[doc = r" Decodes an optional parsed text field, such as a Liquid prevout's explicit asset."]
#[cfg(feature = "liquid")]
pub(crate) fn optional_parsed<T: FromStr>(output: &Value, key: &str) -> Result<Option<T>, Fault>
where
    Cause: From<T::Err>,
{
    optional(output, key, parsed)
}

fn unique(raw: &RawValue) -> Result<Value, Fault> {
    serde_json::from_str::<Unique>(raw.get())
        .map(|Unique(value)| value)
        .map_err(|error| Fault::Json(Cause::from(error)))
}

struct Page {
    values: Vec<Box<RawValue>>,
    too_large: bool,
}

impl<'de> Deserialize<'de> for Page {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(PageVisitor)
    }
}

struct PageVisitor;

impl<'de> Visitor<'de> for PageVisitor {
    type Value = Page;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an Esplora history array")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Page, A::Error> {
        let mut values = Vec::with_capacity(MAX_SCRIPT_HISTORY_PAGE_ENTRIES);
        while values.len() < MAX_SCRIPT_HISTORY_PAGE_ENTRIES {
            match seq.next_element::<Box<RawValue>>()? {
                Some(value) => values.push(value),
                None => {
                    return Ok(Page {
                        values,
                        too_large: false,
                    });
                }
            }
        }
        let mut too_large = false;
        while seq.next_element::<IgnoredAny>()?.is_some() {
            too_large = true;
        }
        Ok(Page { values, too_large })
    }
}

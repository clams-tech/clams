#![doc = "Core Lightning fund output identity, observed amount and spent status."]
use super::{DecodeError, Limits, snapshot::outpoint};
use crate::Cause;
use crate::native_json;
use bitcoin::OutPoint;
use serde_json::Value;

#[doc = " One byte-bounded `ListFunds` output identity and its optional exact millisatoshi amount."]
#[doc = ""]
#[doc = " These observed fields do not establish ownership, spendability, finality, or purpose."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FundOutput {
    outpoint: OutPoint,
    amount_msat: Option<u64>,
    reported_spent: bool,
}

impl FundOutput {
    #[doc = "Whether the retained listfunds row explicitly reports spent status."]
    #[must_use]
    pub const fn reported_spent(self) -> bool {
        self.reported_spent
    }

    #[doc = " Exact funding outpoint reported by the native wallet row."]
    #[must_use]
    pub const fn outpoint(self) -> OutPoint {
        self.outpoint
    }

    #[doc = " Exact observed millisatoshi amount, if supplied by the native row."]
    #[must_use]
    pub const fn amount_msat(self) -> Option<u64> {
        self.amount_msat
    }
}

#[doc = " Decodes one retained `ListFunds` row using the native duplicate-key and byte bounds."]
#[doc = ""]
#[doc = " Amount strings preserve the existing CLN funds replay dialect, including optional"]
#[doc = " `msat` suffixes and Rust's unsigned integer string parsing. Amount semantics remain"]
#[doc = " distinct from normalization and movement fields."]
#[doc = ""]
#[doc = " # Errors"]
#[doc = " Rejects a response larger than `limits`, malformed or duplicate-key JSON, an invalid"]
#[doc = " outpoint, or a present amount that is not an unsigned millisatoshi value."]
pub fn decode_fund_output(bytes: &[u8], limits: Limits) -> Result<FundOutput, DecodeError> {
    if bytes.len() > limits.max_payload_bytes {
        return Err(DecodeError::PayloadTooLarge);
    }
    let object = native_json::object(bytes).map_err(DecodeError::InvalidJson)?;
    let outpoint = outpoint(&object, "txid", "output")?;
    let amount_msat = object
        .get("amount_msat")
        .map(parse_amount)
        .transpose()?
        .flatten();
    Ok(FundOutput {
        outpoint,
        amount_msat,
        reported_spent: object.get("status").and_then(Value::as_str) == Some("spent"),
    })
}

fn parse_amount(value: &Value) -> Result<Option<u64>, DecodeError> {
    let amount = native_json::parse_msat_scalar(value)
        .or_else(|| {
            value
                .as_object()
                .and_then(|object| object.get("msat"))
                .and_then(native_json::parse_msat_scalar)
        })
        .ok_or(DecodeError::InvalidField(Cause::Rejected))?;
    Ok(Some(amount))
}

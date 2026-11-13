#![doc = r" Liquid outputs a history row reports its transaction spends."]
use super::DecodeError;
use crate::{Cause, esplora_json};
use elements::confidential::{Asset, Nonce, Value as ConfidentialValue};
use elements::{AssetId, OutPoint, Script, TxOut, TxOutWitness};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[doc = r" One spent Liquid output, identified by the spending input's previous outpoint."]
#[doc = r""]
#[doc = r" The output carries the reported script and the explicit or committed asset"]
#[doc = r" and value, with a null nonce and no proofs: enough to verify the spending"]
#[doc = r" transaction's commitments, not to unblind the output."]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiquidSpentOutput {
    #[doc = r" The spending input's previous outpoint."]
    pub outpoint: OutPoint,
    #[doc = r" The commitment-only output."]
    pub output: TxOut,
}

pub(super) fn spent_outputs(
    transaction: &Value,
) -> Result<Option<Vec<LiquidSpentOutput>>, DecodeError> {
    let Some(prevouts) = esplora_json::prevouts::<elements::Txid>(transaction)? else {
        return Ok(None);
    };
    prevouts
        .into_iter()
        .map(|prevout| {
            Ok(LiquidSpentOutput {
                outpoint: OutPoint::new(prevout.txid, prevout.vout),
                output: commitment_output(prevout.output)?,
            })
        })
        .collect::<Result<Vec<_>, DecodeError>>()
        .map(Some)
}

fn commitment_output(output: &Value) -> Result<TxOut, DecodeError> {
    Ok(TxOut {
        asset: asset(output)?,
        value: value(output)?,
        nonce: Nonce::Null,
        script_pubkey: Script::from(esplora_json::script_pubkey(output)?),
        witness: TxOutWitness::default(),
    })
}

fn value(output: &Value) -> Result<ConfidentialValue, DecodeError> {
    match (
        esplora_json::explicit_value(output)?,
        esplora_json::optional_hex(output, "valuecommitment")?,
    ) {
        (Some(value), None) => Ok(ConfidentialValue::Explicit(value)),
        (None, Some(commitment)) => ConfidentialValue::from_commitment(&commitment)
            .map_err(|error| DecodeError::InvalidField(Cause::from(error))),
        (Some(_), Some(_)) | (None, None) => Err(DecodeError::InvalidField(Cause::Rejected)),
    }
}

fn asset(output: &Value) -> Result<Asset, DecodeError> {
    match (
        esplora_json::optional_parsed::<AssetId>(output, "asset")?,
        esplora_json::optional_hex(output, "assetcommitment")?,
    ) {
        (Some(asset), None) => Ok(Asset::Explicit(asset)),
        (None, Some(commitment)) => Asset::from_commitment(&commitment)
            .map_err(|error| DecodeError::InvalidField(Cause::from(error))),
        (Some(_), Some(_)) | (None, None) => Err(DecodeError::InvalidField(Cause::Rejected)),
    }
}

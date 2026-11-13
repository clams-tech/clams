#![doc = r" Shared retained active-chain assertion conversion."]
use super::{display, evidence, timestamp};
use clams_bitcoin::archive::ActiveChainSpendInput;
use clams_core::bitcoin::processing::ActiveChainSpendAssertion;

pub(super) fn selection(
    value: Option<&ActiveChainSpendInput>,
) -> Result<Option<ActiveChainSpendAssertion>, String> {
    value
        .map(|value| {
            Ok(ActiveChainSpendAssertion {
                transaction: value.txid.parse().map_err(display)?,
                confirmation: clams_bitcoin::ChainConfirmation::new(
                    value.block_hash.parse().map_err(display)?,
                    value.height,
                    timestamp(value.timestamp)?,
                ),
                tip_hash: value.tip_hash.parse().map_err(display)?,
                tip_height: value.tip_height,
                evidence: evidence(&value.evidence)?,
            })
        })
        .transpose()
}

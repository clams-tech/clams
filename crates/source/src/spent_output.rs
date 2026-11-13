#![doc = r" An output a chain source reported with the transaction that spends it."]
use bitcoin::{OutPoint, TxOut};

#[doc = r" One spent output, identified by the spending input's previous outpoint."]
#[doc = r""]
#[doc = r" The user's chain source is trusted: its value and script are accepted as"]
#[doc = r" reported, without fetching the transaction that created the output."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpentOutput {
    #[doc = r" The spending input's previous outpoint."]
    pub outpoint: OutPoint,
    #[doc = r" The output's value and script."]
    pub output: TxOut,
}

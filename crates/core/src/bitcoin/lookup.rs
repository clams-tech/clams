#![doc = "Output lookup by index in a Bitcoin transaction."]
use bitcoin::{Transaction, TxOut};

#[doc = r" The output at consensus index `vout`, if the transaction has one."]
pub(crate) fn output_at(transaction: &Transaction, vout: u32) -> Option<&TxOut> {
    transaction
        .output
        .iter()
        .zip(0u32..)
        .find(|(_, index)| *index == vout)
        .map(|(output, _)| output)
}

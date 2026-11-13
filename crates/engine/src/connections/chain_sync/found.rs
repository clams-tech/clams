#![doc = "Found: a transaction fetched by id from a chain source with its block."]

use bitcoin::Txid;
use clams_source::SpentOutput;
use clams_storage_sqlite::{ChainHeader, ChainPrevout};

#[doc = "A transaction fetched by id from a chain source, with its block when the source reported one."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Found {
    #[doc = "Identifier the source was asked for."]
    pub(crate) txid: Txid,
    #[doc = "Consensus bytes, witness included."]
    pub(crate) bytes: Vec<u8>,
    #[doc = "Block coordinates of the confirmation, absent while the source reports it unconfirmed."]
    pub(crate) block: Option<ChainHeader>,
    #[doc = "The outputs its inputs spend, when the source reported them with the transaction."]
    pub(crate) spent: Vec<ChainPrevout>,
}

#[doc = "The prevouts a source reported with a transaction, none when it reported none."]
pub(crate) fn prevouts(spent: Option<Vec<SpentOutput>>) -> Vec<ChainPrevout> {
    spent
        .unwrap_or_default()
        .into_iter()
        .map(|spent| ChainPrevout {
            txid: spent.outpoint.txid,
            vout: spent.outpoint.vout,
            value: spent.output.value.to_sat(),
            script: spent.output.script_pubkey.into_bytes(),
        })
        .collect()
}

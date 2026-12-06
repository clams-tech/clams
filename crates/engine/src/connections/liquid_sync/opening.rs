#![doc = "Opens wallet outputs from each acquired batch and its locally retained parents."]

use std::collections::BTreeMap;

use bitcoin::{Txid, hashes::Hash as _};
use clams_liquid_wallet::UnblindError;
use clams_storage_sqlite::LiquidOpenedOutput;
use elements::{Transaction, TxOut};

use super::{LiquidSyncError, fold::parent_txids, session::Session};

impl Session<'_> {
    pub(super) fn open_batch(
        &self,
        txids: &[Txid],
        fetched: &[(Txid, Vec<u8>)],
    ) -> Result<Vec<LiquidOpenedOutput>, LiquidSyncError> {
        let mut transactions: BTreeMap<Txid, Vec<u8>> = fetched.iter().cloned().collect();
        for txid in txids {
            self.include_local(&mut transactions, *txid)?;
        }
        let mut parents = Vec::new();
        for txid in txids {
            if let Some(bytes) = transactions.get(txid) {
                parents.extend(parent_txids(bytes)?);
            }
        }
        for parent in parents {
            self.include_local(&mut transactions, parent)?;
        }
        let mut opened = Vec::new();
        for (txid, bytes) in transactions {
            let transaction: Transaction = elements::encode::deserialize(&bytes)?;
            for (vout, output) in transaction.output.iter().enumerate() {
                if let Some(value) = open_output(
                    &self.scripts,
                    self.viewing,
                    txid,
                    u32::try_from(vout)?,
                    output,
                )? {
                    opened.push(value);
                }
            }
        }
        Ok(opened)
    }

    fn include_local(
        &self,
        transactions: &mut BTreeMap<Txid, Vec<u8>>,
        txid: Txid,
    ) -> Result<(), LiquidSyncError> {
        if let std::collections::btree_map::Entry::Vacant(entry) = transactions.entry(txid)
            && let Some(bytes) = self
                .store
                .read_view()?
                .liquid_archive_transaction(&self.network, txid.to_byte_array())?
        {
            entry.insert(bytes);
        }
        Ok(())
    }
}

pub(crate) fn open_output(
    scripts: &[super::LiquidScript],
    viewing: &[clams_liquid_wallet::Slip77Descriptor],
    txid: Txid,
    vout: u32,
    output: &TxOut,
) -> Result<Option<LiquidOpenedOutput>, LiquidSyncError> {
    let Some(script) = scripts
        .iter()
        .find(|script| script.script == output.script_pubkey.as_bytes())
    else {
        return Ok(None);
    };
    let value =
        if let (Some(asset), Some(value)) = (output.asset.explicit(), output.value.explicit()) {
            Some((asset, value))
        } else {
            let Some(viewing) = viewing.get(usize::try_from(script.member)?) else {
                return Ok(None);
            };
            let encoded_output = elements::encode::serialize(output);
            let encoded_witness = elements::encode::serialize(&output.witness);
            match viewing.unblind_output(script.index, &encoded_output, &encoded_witness) {
                Ok(value) => Some((
                    elements::AssetId::from_slice(&value.asset())
                        .or(Err(LiquidSyncError::Opening(UnblindError::MalformedAsset)))?,
                    value.value(),
                )),
                Err(
                    UnblindError::InvalidProof
                    | UnblindError::MissingNonce
                    | UnblindError::MissingRangeproof
                    | UnblindError::NotConfidential,
                ) => None,
                Err(error) => return Err(LiquidSyncError::Opening(error)),
            }
        };
    Ok(value.map(|(asset, value)| LiquidOpenedOutput {
        txid,
        vout,
        wallet_opened: true,
        asset: asset.into_inner().to_byte_array(),
        value,
        script: output.script_pubkey.as_bytes().to_vec(),
    }))
}

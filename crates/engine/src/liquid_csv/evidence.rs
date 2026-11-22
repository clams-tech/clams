#![doc = "Statement-local and retained Liquid bodies, confirmation coordinates and opened outputs."]

use clams_storage_sqlite::{LiquidHeader, LiquidOpenedOutput};
use elements::{OutPoint, Transaction, Txid, hashes::Hash as _};
use std::collections::{BTreeMap, BTreeSet};

use super::{
    LiquidCsvError, LiquidCsvRequest, hydrate,
    row::{Row, transaction},
    wallet::Wallet,
};
use crate::EngineRead;

#[derive(Default)]
pub(super) struct Evidence {
    pub(super) targets: BTreeSet<Txid>,
    pub(super) bodies: BTreeMap<Txid, Vec<u8>>,
    pub(super) confirmations: BTreeMap<Txid, LiquidHeader>,
    pub(super) opened: BTreeMap<OutPoint, LiquidOpenedOutput>,
}

pub(super) fn inputs(tx: &Transaction) -> impl Iterator<Item = OutPoint> + '_ {
    tx.input
        .iter()
        .filter(|input| !input.is_coinbase() && !input.is_pegin)
        .map(|input| input.previous_output)
}

pub(super) fn archive_id(txid: Txid) -> bitcoin::Txid {
    bitcoin::Txid::from_byte_array(txid.to_byte_array())
}

pub(super) fn collect(
    read: &EngineRead<'_>,
    request: &LiquidCsvRequest<'_>,
    rows: &[Row],
    wallet: &Wallet,
    hydrate: bool,
) -> Result<Evidence, LiquidCsvError> {
    let mut evidence = Evidence::default();
    let mut wanted = BTreeSet::new();
    let mut needs_location = BTreeSet::new();
    for row in rows {
        let (Some(txid), Ok(facts)) = (row.txid, &row.facts) else {
            continue;
        };
        evidence.targets.insert(txid);
        if let Some(consensus) = &facts.consensus {
            evidence.bodies.insert(txid, consensus.clone());
        } else {
            wanted.insert(txid);
        }
        for parent in &facts.parents {
            evidence
                .bodies
                .insert(archive_transaction(parent)?.txid(), parent.clone());
        }
        if facts.confirmation().is_none() {
            needs_location.insert(txid);
        }
    }
    let network = request.network.to_string();
    read_bodies(read, &network, &mut wanted, &mut evidence)?;
    for (id, header) in read.view().liquid_archive_confirmations(
        request.connection_id,
        &network,
        &keys(&needs_location),
    )? {
        let txid = Txid::from_byte_array(id);
        needs_location.remove(&txid);
        evidence.confirmations.insert(txid, header);
    }
    if hydrate && let Some(source) = &wallet.source {
        hydrate::load(
            read,
            request,
            wallet,
            source,
            &wanted,
            &needs_location,
            &mut evidence,
        )?;
    } else {
        hydrate::missing_parents(read, request, &mut evidence)?;
    }
    Ok(evidence)
}

fn keys(ids: &BTreeSet<Txid>) -> Vec<[u8; 32]> {
    ids.iter().map(|id| id.to_byte_array()).collect()
}

pub(super) fn read_bodies(
    read: &EngineRead<'_>,
    network: &str,
    missing: &mut BTreeSet<Txid>,
    evidence: &mut Evidence,
) -> Result<(), LiquidCsvError> {
    missing.retain(|id| !evidence.bodies.contains_key(id));
    for (id, bytes) in read.view().liquid_archive_bodies(network, &keys(missing))? {
        let txid = Txid::from_byte_array(id);
        missing.remove(&txid);
        evidence.bodies.insert(txid, bytes);
    }
    Ok(())
}

pub(super) fn archive_transaction(bytes: &[u8]) -> Result<Transaction, LiquidCsvError> {
    transaction(bytes)
        .map_err(|reason| clams_storage_sqlite::api::StorageError::Corruption(reason).into())
}

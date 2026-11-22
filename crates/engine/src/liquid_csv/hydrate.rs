#![doc = "Explicit provider hydration of missing Liquid transactions, confirmations and opened output values."]

use std::collections::BTreeSet;

use super::{
    LiquidCsvError, LiquidCsvRequest,
    evidence::{Evidence, archive_id, archive_transaction, inputs, read_bodies},
    wallet::Wallet,
};
use crate::{
    EngineRead,
    connections::{
        liquid_sync::{LiquidLookup, LiquidScript, LiquidSyncLimits, open_output},
        onchain_source::{ResolvedOnchainSource, open_onchain_source_client},
        viewing_members,
    },
};
use bitcoin::hashes::Hash as _;
use elements::{OutPoint, Txid};

const LIMITS: LiquidSyncLimits = LiquidSyncLimits {
    max_response_bytes: clams_storage_sqlite::api::catalogue::MAX_RESPONSE_BODY_BYTES,
    max_header_bytes: 4 * 1024,
};

pub(super) fn load(
    read: &EngineRead<'_>,
    request: &LiquidCsvRequest<'_>,
    wallet: &Wallet,
    source: &ResolvedOnchainSource,
    missing: &BTreeSet<Txid>,
    locate: &BTreeSet<Txid>,
    evidence: &mut Evidence,
) -> Result<(), LiquidCsvError> {
    let scripts: Vec<_> = wallet
        .settings
        .derived_scripts()?
        .into_iter()
        .map(|script| LiquidScript {
            member: script.member,
            index: script.index,
            script: script.script.into_bytes(),
        })
        .collect();
    let parents = missing_parents(read, request, evidence)?;
    if missing.is_empty() && locate.is_empty() && parents.is_empty() {
        return open(read, request, wallet, &scripts, evidence);
    }
    let proxy = read.settings()?.tor_proxy;
    let client = open_onchain_source_client(source, LIMITS.max_response_bytes)
        .and_then(|client| client.with_proxy(proxy.as_ref()))
        .map_err(LiquidCsvError::hydrate)?;
    let lookup = LiquidLookup::new(&client, LIMITS).map_err(LiquidCsvError::hydrate)?;
    let requested: Vec<_> = locate.iter().copied().map(archive_id).collect();
    let found = lookup
        .confirmations(&requested)
        .map_err(LiquidCsvError::hydrate)?;
    evidence.confirmations.extend(
        found
            .into_iter()
            .map(|(id, header)| (element_id(id), header)),
    );
    let todo: Vec<_> = missing
        .iter()
        .copied()
        .filter(|id| !locate.contains(id) || evidence.confirmations.contains_key(id))
        .map(archive_id)
        .collect();
    fetch(&lookup, &todo, evidence)?;
    let parents = if todo.is_empty() {
        parents
    } else {
        missing_parents(read, request, evidence)?
    };
    fetch(&lookup, &parents, evidence)?;
    open(read, request, wallet, &scripts, evidence)?;
    Ok(())
}

pub(super) fn missing_parents(
    read: &EngineRead<'_>,
    request: &LiquidCsvRequest<'_>,
    evidence: &mut Evidence,
) -> Result<Vec<bitcoin::Txid>, LiquidCsvError> {
    let mut outpoints = BTreeSet::new();
    for consensus in evidence
        .targets
        .iter()
        .filter_map(|txid| evidence.bodies.get(txid))
    {
        outpoints.extend(inputs(&archive_transaction(consensus)?));
    }
    let network = request.network.to_string();
    let mut parents = outpoints.iter().map(|point| point.txid).collect();
    read_bodies(read, &network, &mut parents, evidence)?;
    let mut missing = BTreeSet::new();
    for point in outpoints {
        if parents.contains(&point.txid)
            && read
                .view()
                .liquid_opened_output(&network, archive_id(point.txid), point.vout)?
                .is_none()
        {
            missing.insert(archive_id(point.txid));
        }
    }
    Ok(missing.into_iter().collect())
}

fn fetch(
    lookup: &LiquidLookup<'_>,
    todo: &[bitcoin::Txid],
    evidence: &mut Evidence,
) -> Result<(), LiquidCsvError> {
    for chunk in todo.chunks(clams_storage_sqlite::MAX_CHECKPOINT_ITEMS) {
        let fetched = lookup
            .transactions(chunk)
            .map_err(LiquidCsvError::hydrate)?;
        evidence.bodies.extend(
            fetched
                .into_iter()
                .map(|(txid, bytes)| (element_id(txid), bytes)),
        );
    }
    Ok(())
}

fn open(
    read: &EngineRead<'_>,
    request: &LiquidCsvRequest<'_>,
    wallet: &Wallet,
    scripts: &[LiquidScript],
    evidence: &mut Evidence,
) -> Result<(), LiquidCsvError> {
    let material = read.view().connection_material(request.connection_id)?;
    let Some(bytes) = material
        .as_ref()
        .and_then(|record| record.liquid_viewing.as_deref())
    else {
        return Ok(());
    };
    let viewing = viewing_members(&wallet.settings, bytes).map_err(LiquidCsvError::hydrate)?;
    for (&txid, consensus) in &evidence.bodies {
        let transaction = archive_transaction(consensus)?;
        for (vout, output) in transaction.output.iter().enumerate() {
            let vout = u32::try_from(vout).map_err(LiquidCsvError::hydrate)?;
            if let Some(value) = open_output(scripts, &viewing, archive_id(txid), vout, output)
                .map_err(LiquidCsvError::hydrate)?
            {
                evidence.opened.insert(OutPoint::new(txid, vout), value);
            }
        }
    }
    Ok(())
}

fn element_id(txid: bitcoin::Txid) -> Txid {
    elements::hashes::Hash::from_byte_array(txid.to_byte_array())
}

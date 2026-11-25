#![doc = r" Closes incremental dirty units across txid and payment-hash links between statement or plugin exchange journals and their owned on-chain or Lightning counterlegs."]

use std::collections::BTreeSet;

use clams_journal::artifact::DirtyUnits;
use clams_journal::decisions::TransferLinkKey;
use clams_journal::statement::StatementDisposition;
use clams_journal::transfer::TransferEndpoint;
use clams_storage_sqlite::{
    MovementLinkKind, UNIT_KIND_BITCOIN_TX, UNIT_KIND_LIGHTNING_HASH, UNIT_KIND_MANAGED_BALANCE,
    UNIT_KIND_STATEMENT_EVENT, lightning_payment_hash, plugin_exchange_connection,
};

use super::{Pending, RecordUnits};
use crate::{Engine, EngineRead, ProjectionError};

fn storage<T>(
    result: Result<T, clams_storage_sqlite::api::StorageError>,
) -> Result<T, ProjectionError> {
    result.map_err(ProjectionError::SourceStorage)
}

#[doc = r" The movement link key under which Lightning records settling `hash` share a payment-hash group."]
fn payment_hash_movement_key(hash: &str) -> (u32, Vec<u8>) {
    (
        MovementLinkKind::PaymentHash.code(),
        format!("hash:{hash}").into_bytes(),
    )
}

#[doc = r" The payment hash a `hash:{payment hash}` movement link key names."]
pub(super) fn movement_key_hash(key: &[u8]) -> Option<String> {
    let hex = key.strip_prefix(b"hash:")?;
    let Ok(text) = std::str::from_utf8(hex) else {
        return None;
    };
    (text.len() == 64).then(|| text.to_owned())
}

#[doc = r" The link keys of the pending statement and plugin exchange units: those their stored journals carry"]
#[doc = r" and those their current statement events and plugin transfers carry."]
fn linked_side_keys(
    engine: &Engine,
    read: &EngineRead<'_>,
    pending: &Pending,
) -> Result<BTreeSet<Vec<u8>>, ProjectionError> {
    let linked = pending
        .units
        .iter()
        .filter(|(kind, _)| matches!(*kind, UNIT_KIND_STATEMENT_EVENT | UNIT_KIND_MANAGED_BALANCE))
        .cloned()
        .collect::<BTreeSet<_>>();
    let mut keys = storage(engine.store.link_keys_of_units(&linked))?
        .into_iter()
        .collect::<BTreeSet<_>>();
    for (kind, key) in &linked {
        if *kind == UNIT_KIND_STATEMENT_EVENT
            && let Ok(id) = std::str::from_utf8(key)
            && let Some(record) = storage(read.view().statement_event(id))?
            && let StatementDisposition::Endpoint(TransferEndpoint::Managed(endpoint)) =
                &record.event.disposition
        {
            keys.extend(endpoint.link_key());
        }
    }
    for connection in &pending.managed {
        keys.extend(storage(
            engine.store.plugin_transfer_link_keys(*connection),
        )?);
    }
    Ok(keys)
}

#[doc = r" Dirties the on-chain transaction of every pending statement or plugin transfer that names a txid, and"]
#[doc = r" seeds the payment-hash group of every one that names a payment hash, before Lightning units close."]
pub(super) fn expand_counterlegs(
    engine: &Engine,
    read: &EngineRead<'_>,
    pending: &mut Pending,
) -> Result<(), ProjectionError> {
    for link_key in linked_side_keys(engine, read, pending)? {
        match TransferLinkKey::parse(&link_key) {
            Some(TransferLinkKey::Txid { txid, .. }) => {
                pending
                    .units
                    .insert((UNIT_KIND_BITCOIN_TX, txid.as_bytes().to_vec()));
            }
            Some(TransferLinkKey::PaymentHash { hash, .. }) => {
                let key = payment_hash_movement_key(hash);
                if !pending.keys.contains(&key) {
                    pending.keys.push(key);
                }
            }
            None => {}
        }
    }
    Ok(())
}

#[doc = r" Dirties every statement or plugin exchange unit linked to a reached on-chain transaction or payment"]
#[doc = r" hash, or to a txid on a touched network, replanning the plugin connections whose unit it adds."]
#[doc = r" Returns whether it added a unit, whose own counterlegs must then close too."]
pub(super) fn expand_linked(
    engine: &Engine,
    pending: &mut Pending,
    records: &RecordUnits,
) -> Result<bool, ProjectionError> {
    let mut txids = records.bitcoin_txids.clone();
    collect_unit_txids(&pending.units, &mut txids);
    let networks = touched_networks(pending);
    let linked = storage(engine.store.units_for_transfer_links(
        &txids,
        &records.payment_hashes,
        &networks,
    ))?;
    let mut added = false;
    for unit in linked {
        if let Some(connection) = plugin_exchange_connection(&unit)
            && !pending.managed.contains(&connection)
        {
            pending.managed.push(connection);
        }
        added |= pending.units.insert(unit);
    }
    Ok(added)
}

#[doc = r" Adds every stored statement journal whose txid or network belongs to the final dirty set."]
pub(super) fn expand_final(
    engine: &Engine,
    units: &mut BTreeSet<(i64, Vec<u8>)>,
    networks: &BTreeSet<String>,
) -> Result<(), ProjectionError> {
    let mut txids = BTreeSet::new();
    collect_unit_txids(units, &mut txids);
    let linked = storage(engine.store.units_for_transfer_links(
        &txids,
        &BTreeSet::new(),
        networks,
    ))?;
    units.extend(
        linked
            .into_iter()
            .filter(|(kind, _)| *kind == UNIT_KIND_STATEMENT_EVENT),
    );
    Ok(())
}

#[doc = r" Whether the final `dirty` set already replaces every statement or plugin exchange unit linked to one of"]
#[doc = r" its on-chain transactions, networks or Lightning payment-hash groups, so correlation sees both sides raw."]
pub(crate) fn links_covered(engine: &Engine, dirty: &DirtyUnits) -> Result<bool, ProjectionError> {
    let mut txids = BTreeSet::new();
    collect_unit_txids(&dirty.units, &mut txids);
    let hashes = dirty
        .units
        .iter()
        .filter(|(kind, _)| *kind == UNIT_KIND_LIGHTNING_HASH)
        .filter_map(|(_, key)| lightning_payment_hash(key))
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    let linked = storage(
        engine
            .store
            .units_for_transfer_links(&txids, &hashes, &dirty.networks),
    )?;
    Ok(linked.iter().all(|unit| dirty.units.contains(unit)))
}

fn collect_unit_txids(units: &BTreeSet<(i64, Vec<u8>)>, out: &mut BTreeSet<String>) {
    for (kind, key) in units {
        if *kind == UNIT_KIND_BITCOIN_TX
            && let Ok(txid) = std::str::from_utf8(key)
        {
            out.insert(txid.to_owned());
        }
    }
}

fn touched_networks(pending: &Pending) -> BTreeSet<String> {
    let mut networks = pending
        .removed
        .iter()
        .filter_map(|(_, previous)| previous.network.clone())
        .collect::<BTreeSet<_>>();
    for source in &pending.sources {
        if pending.every.contains(&source.connection_id)
            && let Some(network) = source
                .previous
                .as_ref()
                .and_then(|previous| previous.network.clone())
        {
            networks.insert(network);
        }
    }
    networks
}

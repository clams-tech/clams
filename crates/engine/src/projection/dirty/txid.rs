#![doc = r" Expands incremental dirty units across statement-to-onchain txid transfer links."]

use std::collections::BTreeSet;

use clams_journal::decisions::parse_txid_link_key;
use clams_journal::statement::StatementDisposition;
use clams_journal::transfer::TransferEndpoint;
use clams_storage_sqlite::{UNIT_KIND_BITCOIN_TX, UNIT_KIND_STATEMENT_EVENT};

use super::Pending;
use crate::{Engine, EngineRead, ProjectionError};

fn storage<T>(
    result: Result<T, clams_storage_sqlite::api::StorageError>,
) -> Result<T, ProjectionError> {
    result.map_err(ProjectionError::SourceStorage)
}

#[doc = r" Closes `pending.units` across `(UNIT_KIND_STATEMENT_EVENT, UNIT_KIND_BITCOIN_TX)` txid links"]
#[doc = r" before statement planning runs, using both stored journal link keys and current statement rows."]
pub(super) fn expand_pending(
    engine: &Engine,
    read: &EngineRead<'_>,
    pending: &mut Pending,
    reached_txids: &BTreeSet<String>,
) -> Result<(), ProjectionError> {
    let mut touched_txids = reached_txids.clone();
    collect_unit_txids(&pending.units, &mut touched_txids);
    let statement_ids = collect_statement_ids(&pending.units);
    for txid in statement_txids(engine, read, &statement_ids)? {
        pending
            .units
            .insert((UNIT_KIND_BITCOIN_TX, txid.as_bytes().to_vec()));
        touched_txids.insert(txid);
    }
    let networks = touched_networks(pending);
    let linked = storage(
        engine
            .store
            .statement_units_for_txid_links(&touched_txids, &networks),
    )?;
    pending.units.extend(linked);
    Ok(())
}

#[doc = r" Adds every stored statement journal whose txid or network belongs to the final dirty set."]
pub(super) fn expand_final(
    engine: &Engine,
    units: &mut BTreeSet<(i64, Vec<u8>)>,
    networks: &BTreeSet<String>,
) -> Result<(), ProjectionError> {
    let mut txids = BTreeSet::new();
    collect_unit_txids(units, &mut txids);
    let linked = storage(
        engine
            .store
            .statement_units_for_txid_links(&txids, networks),
    )?;
    units.extend(linked);
    Ok(())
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

fn collect_statement_ids(units: &BTreeSet<(i64, Vec<u8>)>) -> Vec<String> {
    let mut ids = Vec::new();
    for (kind, key) in units {
        if *kind == UNIT_KIND_STATEMENT_EVENT
            && let Ok(id) = std::str::from_utf8(key)
        {
            ids.push(id.to_owned());
        }
    }
    ids
}

fn statement_txids(
    engine: &Engine,
    read: &EngineRead<'_>,
    statement_ids: &[String],
) -> Result<BTreeSet<String>, ProjectionError> {
    let mut txids = BTreeSet::new();
    if statement_ids.is_empty() {
        return Ok(txids);
    }
    let refs = statement_ids.iter().map(String::as_str).collect::<Vec<_>>();
    for link_key in storage(engine.store.statement_link_keys(&refs))? {
        if let Some((_, txid)) = parse_txid_link_key(&link_key) {
            txids.insert(txid.to_owned());
        }
    }
    for id in statement_ids {
        if let Some(record) = storage(read.view().statement_event(id))?
            && let StatementDisposition::Endpoint(TransferEndpoint::Managed(endpoint)) =
                &record.event.disposition
            && let Some(txid) = endpoint.txid()
        {
            txids.insert(txid.to_owned());
        }
    }
    Ok(txids)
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

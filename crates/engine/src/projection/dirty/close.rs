#![doc = r" Closes the seeds over link keys and adds the units of every network whose context changed and the unattributed Lightning records of every node whose channels changed."]

use std::collections::BTreeSet;

use clams_journal::artifact::{DirtyUnits, SourceContext};
use clams_ledger::Instrument;
use clams_storage_sqlite::{
    LN_CHAIN_MOVE_ORIGIN, LN_CHANNEL_ORIGIN, ONCHAIN_TRANSACTION_ORIGIN,
    UNIT_KIND_LIGHTNING_RECORD, movement_units,
};

use super::{Dirty, Pending, RecordUnits, seed};
use crate::{Engine, ProjectionError};

#[doc = r" Origin codes of the facts a Lightning node holds about its chain: wallet transactions, chain moves and"]
#[doc = r" channels. A change to one can change any on-chain journal of the node's network. Channel moves are"]
#[doc = r" payment facts the on-chain planner never reads."]
const CHAIN_FACT_ORIGINS: [u32; 3] = [
    ONCHAIN_TRANSACTION_ORIGIN,
    LN_CHAIN_MOVE_ORIGIN,
    LN_CHANNEL_ORIGIN,
];

fn storage<T>(
    result: Result<T, clams_storage_sqlite::api::StorageError>,
) -> Result<T, ProjectionError> {
    result.map_err(ProjectionError::SourceStorage)
}

fn seeds(
    engine: &Engine,
    pending: &Pending,
) -> Result<Vec<clams_storage_sqlite::MovementRef>, ProjectionError> {
    let mut seeds = Vec::new();
    for connection in &pending.stamped {
        seeds.extend(storage(
            engine
                .store
                .movements_stamped_after(*connection, pending.covered_revision),
        )?);
    }
    for connection in &pending.every {
        seeds.extend(storage(engine.store.movements_of(*connection))?);
    }
    Ok(seeds)
}

#[doc = r" The Lightning record units, of every node whose channel rows the closure reached, whose journal posts"]
#[doc = r" to that node's unattributed instrument. A channel row maps the channel ids the node's payments,"]
#[doc = r" invoices and forwards name to the funding they post to, so a row that arrives or changes later can"]
#[doc = r" move such a record onto a channel. A record already posted to a channel is not redone when the node's"]
#[doc = r" channel identifiers later change, so a channel row restamped by a balance change redoes only the"]
#[doc = r" node's unattributed records. A mapped channel's identifiers can change in a corrected export, so"]
#[doc = r" its connection's existing Lightning record journals also need reclassification."]
fn unattributed_record_units(
    engine: &Engine,
    reached: &[clams_storage_sqlite::ChangedMovement],
) -> Result<Vec<(i64, Vec<u8>)>, ProjectionError> {
    let nodes: BTreeSet<_> = reached
        .iter()
        .filter(|movement| movement.origin_kind == LN_CHANNEL_ORIGIN)
        .map(|movement| movement.connection_id)
        .collect();
    let mut units = Vec::new();
    for node in nodes {
        let retained = if storage(engine.read().and_then(|read| read.connection(node)))?
            .is_some_and(|connection| {
                connection.kind == clams_storage_sqlite::api::ConnectionKind::Custom
            }) {
            storage(engine.store.journal_units_of_connection(node))?
        } else {
            storage(
                engine
                    .store
                    .journal_units_of_instrument(Instrument::unattributed(node)),
            )?
        };
        units.extend(
            retained
                .into_iter()
                .filter(|(kind, _)| *kind == UNIT_KIND_LIGHTNING_RECORD),
        );
    }
    Ok(units)
}

fn network_of(
    contexts: &[SourceContext],
    connection: clams_ledger::ConnectionId,
) -> Option<String> {
    contexts
        .iter()
        .find(|context| context.connection_id == connection)
        .and_then(|context| context.network.clone())
}

#[doc = r" The network whose every on-chain journal a changed movement dirties: the network of a Lightning node"]
#[doc = r" whose chain facts changed."]
fn chain_fact_network(
    pending: &Pending,
    contexts: &[SourceContext],
    movement: &clams_storage_sqlite::ChangedMovement,
) -> Option<String> {
    let node = pending
        .sources
        .iter()
        .any(|source| source.connection_id == movement.connection_id && source.node);
    if node && CHAIN_FACT_ORIGINS.contains(&movement.origin_kind) {
        return network_of(contexts, movement.connection_id);
    }
    None
}

#[doc = r" The Lightning record and Liquid transaction units the seeds reach, with the unattributed Lightning"]
#[doc = r" records of nodes whose channels changed, before the build's source contexts are known."]
pub(super) fn record_units(
    engine: &Engine,
    pending: &Pending,
) -> Result<RecordUnits, ProjectionError> {
    let reached = storage(
        engine
            .store
            .close_links(&seeds(engine, pending)?, &pending.keys),
    )?;
    let mut units = pending.units.clone();
    units.extend(unattributed_record_units(engine, &reached)?);
    let mut payment_hashes = pending
        .keys
        .iter()
        .filter(|(kind, _)| *kind == clams_storage_sqlite::MovementLinkKind::PaymentHash.code())
        .filter_map(|(_, key)| super::links::movement_key_hash(key))
        .collect::<BTreeSet<_>>();
    for movement in reached {
        payment_hashes.extend(
            movement
                .payment_hash_keys
                .iter()
                .filter_map(|key| super::links::movement_key_hash(key)),
        );
        units.extend(movement_units(
            movement.connection_id,
            movement.origin_kind == ONCHAIN_TRANSACTION_ORIGIN,
            &movement.origin_id,
            &movement.transaction_keys,
        ));
    }
    let of_kind = |kind: i64| DirtyUnits {
        units: units
            .iter()
            .filter(|(unit, _)| *unit == kind)
            .cloned()
            .collect(),
        ..DirtyUnits::default()
    };
    let mut bitcoin_txids = BTreeSet::new();
    for (unit, key) in &units {
        if *unit == clams_storage_sqlite::UNIT_KIND_BITCOIN_TX
            && let Ok(txid) = std::str::from_utf8(key)
        {
            bitcoin_txids.insert(txid.to_owned());
        }
    }
    Ok(RecordUnits {
        lightning: of_kind(UNIT_KIND_LIGHTNING_RECORD),
        liquid: of_kind(clams_storage_sqlite::UNIT_KIND_LIQUID_TRANSACTION),
        bitcoin_txids,
        payment_hashes,
    })
}

#[doc = r" The dirty units: those reached from the seeds and from every connection whose context changed, the"]
#[doc = r" unattributed Lightning records of nodes whose channels changed, the networks whose on-chain units"]
#[doc = r" are all dirty, and the networks whose node facts changed."]
pub(super) fn units(
    engine: &Engine,
    mut pending: Pending,
    contexts: &[SourceContext],
) -> Result<Dirty, ProjectionError> {
    let mut networks = changed_networks(engine, &mut pending, contexts)?;
    let reached = storage(
        engine
            .store
            .close_links(&seeds(engine, &pending)?, &pending.keys),
    )?;
    let mut node_networks = BTreeSet::new();
    let mut units = std::mem::take(&mut pending.units);
    units.extend(unattributed_record_units(engine, &reached)?);
    for movement in reached {
        let chain_fact = chain_fact_network(&pending, contexts, &movement);
        node_networks.extend(chain_fact.clone());
        networks.extend(chain_fact);
        units.extend(movement_units(
            movement.connection_id,
            movement.origin_kind == ONCHAIN_TRANSACTION_ORIGIN,
            &movement.origin_id,
            &movement.transaction_keys,
        ));
    }
    node_networks.extend(closed_channel_networks(engine, &pending, contexts)?);
    super::links::expand_final(engine, &mut units, &networks)?;
    Ok(Dirty {
        units: DirtyUnits { units, networks },
        node_networks,
    })
}

#[doc = r" The networks of LND nodes whose archive gained an HTLC or forward on a closed channel: that"]
#[doc = r" close releases the channel's running balance, so the node's transactions are replanned."]
fn closed_channel_networks(
    engine: &Engine,
    pending: &Pending,
    contexts: &[SourceContext],
) -> Result<BTreeSet<String>, ProjectionError> {
    let mut networks = BTreeSet::new();
    for connection in &pending.stamped {
        if storage(
            engine
                .store
                .lnd_closed_channel_flows_changed(*connection, pending.covered_revision),
        )? {
            networks.extend(network_of(contexts, *connection));
        }
    }
    Ok(networks)
}

fn changed_networks(
    engine: &Engine,
    pending: &mut Pending,
    contexts: &[SourceContext],
) -> Result<BTreeSet<String>, ProjectionError> {
    let mut networks = BTreeSet::new();
    let sources = pending.sources.clone();
    for source in &sources {
        let context = contexts
            .iter()
            .find(|context| context.connection_id == source.connection_id);
        let network = context.and_then(|context| context.network.clone());
        let included = context.is_some_and(|context| context.included);
        let moved = seed::needs_every_unit(source, pending.covered_revision)
            || source.previous.as_ref().is_some_and(|previous| {
                previous.network != network || previous.included != included
            });
        if moved {
            networks.extend(network);
            networks.extend(
                source
                    .previous
                    .iter()
                    .filter_map(|previous| previous.network.clone()),
            );
            let old = seed::every_unit(engine, pending, source)?;
            pending
                .keys
                .extend(storage(engine.store.link_keys_of(&old))?);
        }
    }
    for (_, previous) in &pending.removed {
        networks.extend(previous.network.clone());
    }
    Ok(networks)
}

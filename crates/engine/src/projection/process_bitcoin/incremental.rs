#![doc = r" Which transactions of one network an incremental build replans, and what it keeps of the rest."]

use std::collections::BTreeSet;

use bitcoin::Txid;
use clams_storage_sqlite::UNIT_KIND_BITCOIN_TX;

use super::{ConnectionKind, Engine, ProjectionError, Source, scan::Scan};
use crate::projection::dirty::Dirty;

fn transaction(key: &[u8]) -> Option<Txid> {
    if let Ok(text) = std::str::from_utf8(key)
        && let Ok(txid) = text.parse::<Txid>()
    {
        return Some(txid);
    }
    None
}

#[doc = r" The transactions of `network` an incremental build replans, which become dirty units: the dirty transactions the"]
#[doc = r" scan holds or names. When a node reports any of them, or the node's chain facts changed, every transaction its"]
#[doc = r" archive holds or names is replanned too, with those of its stored node journals, so the claims between a funding,"]
#[doc = r" its close and the spends of the close are rebuilt whole."]
pub(super) fn select(
    engine: &Engine,
    scan: &Scan<'_>,
    (network, group): (&str, &[Source]),
    dirty: &mut Dirty,
) -> Result<BTreeSet<Txid>, ProjectionError> {
    let changed = dirty
        .units
        .units
        .iter()
        .filter(|(kind, _)| *kind == UNIT_KIND_BITCOIN_TX)
        .filter_map(|(_, key)| transaction(key));
    let mut selection = scan.known(changed)?;
    let has_node = group
        .iter()
        .any(|source| matches!(source.kind, ConnectionKind::Lnd | ConnectionKind::CoreLn));
    if has_node {
        let held = scan.node_transactions()?;
        let node_changed = dirty.node_networks.contains(network);
        if node_changed || selection.iter().any(|id| held.contains(id)) {
            selection.extend(held);
        }
        if node_changed {
            let stored = engine
                .store
                .node_journal_units(network)
                .map_err(ProjectionError::SourceStorage)?;
            selection.extend(stored.iter().filter_map(|key| transaction(key)));
        }
    }
    dirty.units.units.extend(
        selection
            .iter()
            .map(|id| (UNIT_KIND_BITCOIN_TX, id.to_string().into_bytes())),
    );
    Ok(selection)
}

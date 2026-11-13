#![doc = "Reclassifies Liquid units when the book's owned wallet or accounting scope changes."]

use clams_storage_sqlite::{
    MovementRef, UNIT_KIND_LIQUID_TRANSACTION,
    api::{ConnectionKind, PageLimit},
};

use super::{Pending, seed};
use crate::{Engine, ProjectionError};

pub(super) fn extend(
    engine: &Engine,
    pending: &mut Pending,
    old: &mut Vec<MovementRef>,
) -> Result<(), ProjectionError> {
    let read = engine.read().map_err(ProjectionError::SourceStorage)?;
    let mut wallets = std::collections::BTreeSet::new();
    let mut cursor = None;
    loop {
        let page = read
            .connection_descriptors(cursor.as_ref(), PageLimit::default())
            .map_err(ProjectionError::SourceStorage)?;
        for descriptor in page.items {
            if descriptor.connection.kind == ConnectionKind::LiquidDescriptor {
                wallets.insert(descriptor.connection.id);
            }
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    let mut changed = pending.sources.iter().any(|source| {
        wallets.contains(&source.connection_id)
            && seed::needs_every_unit(source, pending.covered_revision)
    });
    for (connection, _) in &pending.removed {
        let units = engine
            .store
            .journal_units_of_connection(*connection)
            .map_err(ProjectionError::SourceStorage)?;
        changed |= units
            .iter()
            .any(|(kind, _)| *kind == UNIT_KIND_LIQUID_TRANSACTION);
    }
    if changed {
        for source in pending.sources.clone() {
            if wallets.contains(&source.connection_id)
                && !pending.every.contains(&source.connection_id)
            {
                old.extend(seed::every_unit(engine, pending, &source)?);
            }
        }
    }
    Ok(())
}

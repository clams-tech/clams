#![doc = r" The Lightning records and payment-hash groups a dirty set reaches, loaded by key."]

use super::members::{Family, Members};
use super::{Sink, archive, groups, nwc, phoenixd};
use crate::Engine;
use crate::projection::archive_materialization::Authorities;
use crate::projection::process::ProcessArchivedPlan;
use crate::projection::settlements::root::GroupOptions;
use crate::projection::{CancellationToken, ProjectionError};
use clams_ledger::ConnectionId;
use std::collections::BTreeSet;
use std::str::FromStr as _;

#[doc = r" The connection and provider id a Lightning record unit `connection:provider id` names."]
fn record_of(unit: &[u8]) -> Option<(ConnectionId, &[u8])> {
    let at = unit.iter().position(|byte| *byte == b':')?;
    let (connection, provider) = unit.split_at(at);
    let Ok(text) = std::str::from_utf8(connection) else {
        return None;
    };
    let Ok(connection) = ConnectionId::from_str(text) else {
        return None;
    };
    Some((connection, provider.get(1..)?))
}

#[doc = r" Journals and issues one connection's run of dirty archived records."]
fn flush(
    engine: &Engine,
    batch: Option<(&ProcessArchivedPlan, Vec<&[u8]>)>,
    sink: &mut Sink<'_>,
    authorities: &mut Authorities,
    keys: &mut BTreeSet<Vec<u8>>,
) -> Result<(), ProjectionError> {
    match batch {
        Some((plan, ids)) => archive::project_records(engine, plan, &ids, sink, authorities, keys),
        None => Ok(()),
    }
}

#[doc = r" Journals and issues the dirty `records` that settle alone and every payment-hash group they belong to;"]
#[doc = r" returns the link keys of those groups. Consecutive archived records of one connection are read as one"]
#[doc = r" batch."]
pub(super) fn project_keyed<'a>(
    engine: &Engine,
    members: &Members,
    records: impl Iterator<Item = &'a [u8]>,
    sink: &mut Sink<'_>,
    authorities: &mut Authorities,
    cancellation: &CancellationToken,
) -> Result<BTreeSet<Vec<u8>>, ProjectionError> {
    let mut keys = BTreeSet::new();
    let mut batch: Option<(&ProcessArchivedPlan, Vec<&[u8]>)> = None;
    for unit in records {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        let Some((connection, provider_id)) = record_of(unit) else {
            continue;
        };
        let Some(member) = members.of(connection) else {
            continue;
        };
        if let Some((open, ids)) = batch.as_mut()
            && open.connection_id == connection
        {
            ids.push(provider_id);
            continue;
        }
        flush(engine, batch.take(), sink, authorities, &mut keys)?;
        match &member.family {
            Family::Archive(plan) => batch = Some((plan, vec![provider_id])),
            Family::Nwc(policy) => {
                nwc::project_record(engine, connection, policy, provider_id, sink, &mut keys)?;
            }
            Family::Phoenixd => {
                phoenixd::project_record(engine, connection, provider_id, sink, &mut keys)?;
            }
        }
    }
    flush(engine, batch, sink, authorities, &mut keys)?;
    let native = members.root_options()?;
    let options = GroupOptions {
        native: &native,
        nwc: members.nwc_options(),
        channels: members.channels(),
    };
    for key in &keys {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        groups::project_key(engine, members, &options, key, sink, authorities)?;
    }
    Ok(keys)
}

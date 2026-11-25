#![doc = r" Finds the units of source facts a journal build must redo since the active generation."]

use std::collections::BTreeSet;

use clams_journal::artifact::{DirtyUnits, SourceContext};
use clams_storage_sqlite::api::PublishedGeneration;
use clams_storage_sqlite::{ConnectionSource, StoredSource};

use super::{Engine, ProjectionError};

mod close;
mod links;
mod liquid;
mod managed;
mod seed;
mod stale;

pub(crate) use links::links_covered;
pub(crate) use stale::generation_is_stale;

#[doc = r" The units a build redoes, with the networks whose node chain facts changed: the planner replans the"]
#[doc = r" transactions their nodes hold."]
pub(crate) struct Dirty {
    pub(crate) units: DirtyUnits,
    pub(crate) node_networks: BTreeSet<String>,
}

#[doc = r" The Lightning record, Liquid transaction and Bitcoin txid units an incremental build redoes,"]
#[doc = r" read from one closure of its seeds over link keys before the build's source contexts are known,"]
#[doc = r" with the payment hashes whose Lightning groups it redoes."]
pub(crate) struct RecordUnits {
    pub(crate) lightning: DirtyUnits,
    pub(crate) liquid: DirtyUnits,
    pub(crate) bitcoin_txids: BTreeSet<String>,
    pub(crate) payment_hashes: BTreeSet<String>,
}

#[doc = r" What the next build redoes."]
#[derive(Clone)]
pub(crate) enum Scope {
    #[doc = r" Every unit."]
    Full,
    #[doc = r" The units the seeds reach, once movements are current."]
    Units(Pending),
}

#[doc = r" The seeds found before the movements were refreshed."]
#[derive(Clone, Default)]
pub(crate) struct Pending {
    covered_revision: u64,
    sources: Vec<ConnectionSource>,
    removed: Vec<(clams_ledger::ConnectionId, StoredSource)>,
    stamped: Vec<clams_ledger::ConnectionId>,
    every: Vec<clams_ledger::ConnectionId>,
    managed: Vec<clams_ledger::ConnectionId>,
    keys: Vec<(u32, Vec<u8>)>,
    units: BTreeSet<(i64, Vec<u8>)>,
}

#[doc = r" Whether a build is a full rebuild, or else which seeds an incremental build starts from."]
pub(super) fn scope(
    engine: &Engine,
    active: Option<&PublishedGeneration>,
    root: &clams_storage_sqlite::api::RootInfo,
    full: bool,
) -> Result<Scope, ProjectionError> {
    let Some(active) = active else {
        return Ok(Scope::Full);
    };
    if full
        || active.chart_revision != root.chart_revision
        || active.code_version != super::code_version::current()
    {
        return Ok(Scope::Full);
    }
    seed::find(engine, active.covered_revision.0).map(Scope::Units)
}

#[doc = r" How a connection's movements are brought up to date before the build."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MovementRefresh {
    #[doc = r" Nothing in the connection's archive, policy or configuration moved."]
    Skip,
    #[doc = r" Every movement is rewritten from the archive."]
    Full,
    #[doc = r" Only the movements of archive rows stamped after this revision are replaced."]
    Stamped(u64),
}

impl Scope {
    #[doc = r" Link keys of affected movements before their archive rows were refreshed."]
    pub(crate) fn previous_link_keys(&self) -> &[(u32, Vec<u8>)] {
        match self {
            Self::Full => &[],
            Self::Units(pending) => &pending.keys,
        }
    }

    #[doc = r" How the connection's movements are refreshed under this scope."]
    pub(crate) fn movement_refresh(
        &self,
        connection: clams_ledger::ConnectionId,
    ) -> MovementRefresh {
        match self {
            Self::Full => MovementRefresh::Full,
            Self::Units(pending) if pending.every.contains(&connection) => MovementRefresh::Full,
            Self::Units(pending) if pending.stamped.contains(&connection) => {
                MovementRefresh::Stamped(pending.covered_revision)
            }
            Self::Units(_) => MovementRefresh::Skip,
        }
    }

    #[doc = r" The managed-balance activities a build replans: every one when it redoes every unit, and otherwise"]
    #[doc = r" the unlinked activities of the seeded plugin connections and every side of each dirty transfer."]
    pub(crate) fn managed_balance(&self) -> super::managed_balance::Selection {
        match self {
            Self::Full => super::managed_balance::Selection::Every,
            Self::Units(pending) => super::managed_balance::Selection::Units {
                connections: pending.managed.iter().copied().collect(),
                link_keys: pending
                    .units
                    .iter()
                    .filter(|(kind, _)| *kind == clams_storage_sqlite::UNIT_KIND_MANAGED_BALANCE)
                    .filter_map(|(_, key)| clams_storage_sqlite::managed_balance_link_key(key))
                    .collect(),
            },
        }
    }

    #[doc = r" The Lightning record and Liquid transaction units the seeds reach once movements are refreshed,"]
    #[doc = r" closed across txid and payment-hash transfer links until no statement or plugin exchange unit"]
    #[doc = r" joins; `None` when every unit is dirty."]
    pub(super) fn close_transfer_links(
        &mut self,
        engine: &Engine,
        read: &crate::EngineRead<'_>,
    ) -> Result<Option<RecordUnits>, ProjectionError> {
        let Self::Units(pending) = self else {
            return Ok(None);
        };
        loop {
            links::expand_counterlegs(engine, read, pending)?;
            let records = close::record_units(engine, pending)?;
            if !links::expand_linked(engine, pending, &records)? {
                return Ok(Some(records));
            }
        }
    }

    #[doc = r" The statement events a build replans: those of the dirty statement units; `None` when every event is."]
    pub(crate) fn statement_events(&self) -> Result<Option<Vec<String>>, ProjectionError> {
        let Self::Units(pending) = self else {
            return Ok(None);
        };
        pending
            .units
            .iter()
            .filter(|(kind, _)| *kind == clams_storage_sqlite::UNIT_KIND_STATEMENT_EVENT)
            .map(|(_, key)| {
                String::from_utf8(key.clone()).map_err(ProjectionError::invalid_because(
                    "a statement unit key is not text",
                ))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some)
    }

    #[doc = r" The dirty units once movements are refreshed and the build's source contexts are known;"]
    #[doc = r" `None` when every unit is dirty."]
    pub(super) fn units(
        self,
        engine: &Engine,
        contexts: &[SourceContext],
    ) -> Result<Option<Dirty>, ProjectionError> {
        match self {
            Self::Full => Ok(None),
            Self::Units(pending) => close::units(engine, pending, contexts).map(Some),
        }
    }
}

#[doc = r" Whether on-chain planning, which redid the transactions and networks in `planned`, covers everything the"]
#[doc = r" final `dirty` units replace on-chain."]
pub(super) fn onchain_planned(planned: &DirtyUnits, dirty: &DirtyUnits) -> bool {
    let kind = clams_storage_sqlite::UNIT_KIND_BITCOIN_TX;
    dirty.networks.is_subset(&planned.networks)
        && dirty
            .units
            .iter()
            .filter(|(unit, _)| *unit == kind)
            .all(|unit| planned.units.contains(unit))
}

#[doc = r" Whether `planned` and `dirty` name the same Lightning record units, so planning redid exactly the"]
#[doc = r" units the build replaces."]
pub(super) fn same_lightning_records(planned: &DirtyUnits, dirty: &DirtyUnits) -> bool {
    let records = |units: &DirtyUnits| {
        units
            .units
            .iter()
            .filter(|(kind, _)| *kind == clams_storage_sqlite::UNIT_KIND_LIGHTNING_RECORD)
            .cloned()
            .collect::<BTreeSet<_>>()
    };
    records(planned) == records(dirty)
}

#[doc = r" Whether `planned` includes every statement event unit the final `dirty` set replaces."]
pub(super) fn same_statement_events(planned: &[String], dirty: &DirtyUnits) -> bool {
    let planned = planned
        .iter()
        .map(|id| id.as_bytes().to_vec())
        .collect::<BTreeSet<_>>();
    dirty
        .units
        .iter()
        .filter(|(kind, _)| *kind == clams_storage_sqlite::UNIT_KIND_STATEMENT_EVENT)
        .all(|(_, key)| planned.contains(key))
}

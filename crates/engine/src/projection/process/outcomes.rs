#![doc = r" Derives every source outcome of a journal process from the configuration, sync state, archive, journals and issues."]

mod select;
mod tally;

use super::JournalSourceOutcome;
use crate::projection::ProjectionError;
use crate::{Engine, EngineRead};

pub(crate) use select::connection_coverage;
pub(super) use select::{Selection, wallet_state};

#[doc = r" The outcome of every source the root holds: statements first, then one row per source by"]
#[doc = r" connection, then one unattributed row for journals and issues no source owns."]
pub(super) fn derive(engine: &Engine) -> Result<Vec<JournalSourceOutcome>, ProjectionError> {
    let read = engine.read().map_err(ProjectionError::SourceStorage)?;
    tally::fill(engine, &read, Selection::select(engine, &read)?)
}

impl Selection {
    #[doc = r" The outcomes with no records, journals or issues counted yet, in final order."]
    pub(super) fn outcomes(&self) -> Vec<JournalSourceOutcome> {
        self.rows.iter().map(|row| row.outcome.clone()).collect()
    }

    #[doc = "The networks whose on-chain lifecycle evidence comes from mapped node rows."]
    pub(super) fn mapped_lightning_networks(
        &self,
    ) -> impl Iterator<Item = (clams_ledger::ConnectionId, String)> + '_ {
        self.rows.iter().filter_map(|row| match &row.records {
            select::Records::Archive(plan)
                if matches!(plan.archive, super::ArchivedRecords::LightningCsv) =>
            {
                Some((plan.connection_id, plan.options.network.to_string()))
            }
            select::Records::None
            | select::Records::Archive(_)
            | select::Records::Nwc
            | select::Records::Phoenixd
            | select::Records::Plugin => None,
        })
    }
}

#[doc = r" Selects every source without counting anything."]
pub(super) fn select(engine: &Engine, read: &EngineRead<'_>) -> Result<Selection, ProjectionError> {
    Selection::select(engine, read)
}

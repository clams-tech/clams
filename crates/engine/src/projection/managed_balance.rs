#![doc = r" Plans the plugin connections' managed-balance activities into journals and review issues, each under its transfer's or its own unit, a bounded page at a time."]

mod emit;
mod exchange;
mod rules;

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::artifact::UnitIssue;
use clams_journal::plugin::PluginId;
use clams_journal::transfer::managed_balance::{
    ManagedBalanceActivity, plan_managed_balance_activities,
};
use clams_ledger::{ConnectionId, Instrument};
use clams_storage_sqlite::MAX_PLUGIN_PAGE_ROWS;

use super::{CancellationToken, DirectJournals, ProjectionError, PushJournal};
use crate::{Engine, EngineRead};

#[doc = r" Which managed-balance activities a build replans."]
pub(crate) enum Selection {
    #[doc = r" Every activity of every active plugin connection."]
    Every,
    #[doc = r" The unlinked activities of `connections`, and every side of each transfer in `link_keys`."]
    Units {
        #[doc = r" The plugin connections whose activities without a transfer link are replanned."]
        connections: BTreeSet<ConnectionId>,
        #[doc = r" The transfer link keys whose every side is replanned."]
        link_keys: BTreeSet<String>,
    },
}

struct Planner<'a, 'p> {
    engine: &'a Engine,
    known: BTreeSet<Instrument>,
    plugin_ids: BTreeMap<ConnectionId, PluginId>,
    rules: clams_journal::rules::AccountRules,
    sorter: &'a mut PushJournal<'p>,
    issues: &'a mut Vec<UnitIssue>,
}

#[doc = r" Plans the `selection` of managed-balance activities of the active plugin connections. Journals go to"]
#[doc = r" `sorter` under each activity's managed-balance unit, accounting unknowns to `issues`."]
#[doc = r""]
#[doc = r" Every activity is planned with every stored activity sharing its transfer link key, so it plans"]
#[doc = r" exactly as it would with the whole book at once."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails on cancellation, storage errors, invalid account rules or an activity the planner rejects."]
pub(super) fn plan(
    engine: &Engine,
    read: &EngineRead<'_>,
    selection: &Selection,
    sorter: &mut PushJournal<'_>,
    issues: &mut Vec<UnitIssue>,
    cancellation: &CancellationToken,
) -> Result<(), ProjectionError> {
    if let Selection::Units {
        connections,
        link_keys,
    } = selection
        && connections.is_empty()
        && link_keys.is_empty()
    {
        return Ok(());
    }
    let active = rules::plugin_connections(read)?;
    if active.is_empty() {
        return Ok(());
    }
    let mut plugin_ids = BTreeMap::new();
    for connection in &active {
        let plugin_id = read
            .view()
            .connection_plugin(*connection)
            .map_err(ProjectionError::SourceStorage)?
            .ok_or_else(|| {
                ProjectionError::InvalidRequest("active plugin connection lacks its plugin id")
            })?;
        plugin_ids.insert(*connection, plugin_id);
    }
    let mut planner = Planner {
        engine,
        known: engine
            .store
            .managed_account_instruments()
            .map_err(ProjectionError::SourceStorage)?,
        plugin_ids,
        rules: rules::account_rules(read, &active)?,
        sorter,
        issues,
    };
    match selection {
        Selection::Every => {
            for connection in active {
                planner.connection(connection, Linked::Included, cancellation)?;
            }
        }
        Selection::Units {
            connections,
            link_keys,
        } => {
            for connection in active.iter().filter(|id| connections.contains(id)) {
                planner.connection(*connection, Linked::Excluded, cancellation)?;
            }
            let active = active.into_iter().collect::<BTreeSet<_>>();
            planner.transfers(link_keys, &active, cancellation)?;
        }
    }
    Ok(())
}

#[doc = r" Plans the exchange fills and BTC transfers of the selected active plugin connections into `direct`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails on cancellation, storage errors, invalid account rules or a stored fact the planner rejects."]
pub(super) fn plan_exchange(
    engine: &Engine,
    read: &EngineRead<'_>,
    selection: &Selection,
    direct: &mut DirectJournals<'_>,
    cancellation: &CancellationToken,
) -> Result<(), ProjectionError> {
    for connection in rules::plugin_connections(read)? {
        let selected = match selection {
            Selection::Every => true,
            Selection::Units { connections, .. } => connections.contains(&connection),
        };
        if selected {
            exchange::plan(engine, read, connection, direct, cancellation)?;
        }
    }
    Ok(())
}

#[doc = r" Whether a connection's pages plan its activities with a transfer link key too."]
#[derive(Clone, Copy, Eq, PartialEq)]
enum Linked {
    Included,
    Excluded,
}

fn cancelled(cancellation: &CancellationToken) -> Result<(), ProjectionError> {
    if cancellation.is_cancelled() {
        return Err(ProjectionError::Cancelled { artifact: None });
    }
    Ok(())
}

impl Planner<'_, '_> {
    fn connection(
        &mut self,
        connection: ConnectionId,
        linked: Linked,
        cancellation: &CancellationToken,
    ) -> Result<(), ProjectionError> {
        let mut after: Option<String> = None;
        loop {
            cancelled(cancellation)?;
            let mut page = self
                .engine
                .store
                .managed_activities_page(connection, after.as_deref(), MAX_PLUGIN_PAGE_ROWS)
                .map_err(ProjectionError::SourceStorage)?;
            let Some(last) = page.last() else {
                return Ok(());
            };
            after = Some(last.source_event_id().to_owned());
            if linked == Linked::Excluded {
                page.retain(|activity| activity.clearing().is_none());
            }
            self.page(page)?;
        }
    }

    #[doc = r" Plans every stored side of each transfer in `link_keys`, a bounded number of keys at a time, and"]
    #[doc = r" places the sides of `active` connections."]
    fn transfers(
        &mut self,
        link_keys: &BTreeSet<String>,
        active: &BTreeSet<ConnectionId>,
        cancellation: &CancellationToken,
    ) -> Result<(), ProjectionError> {
        let mut keys = link_keys.iter();
        loop {
            cancelled(cancellation)?;
            let chunk = keys
                .by_ref()
                .take(MAX_PLUGIN_PAGE_ROWS)
                .cloned()
                .collect::<BTreeSet<_>>();
            if chunk.is_empty() {
                return Ok(());
            }
            let sides = self
                .engine
                .store
                .managed_activities_linked(&chunk)
                .map_err(ProjectionError::SourceStorage)?;
            let batch = sides.into_values().collect::<Vec<_>>();
            self.place(&batch, |activity| active.contains(&activity.connection()))?;
        }
    }

    fn page(&mut self, page: Vec<ManagedBalanceActivity>) -> Result<(), ProjectionError> {
        let keys = page
            .iter()
            .filter_map(|activity| activity.clearing().map(|(_, key)| key.to_owned()))
            .collect::<BTreeSet<_>>();
        let own = page
            .iter()
            .map(|activity| (activity.connection(), activity.source_event_id().to_owned()))
            .collect::<BTreeSet<_>>();
        let partners: BTreeMap<_, _> = if keys.is_empty() {
            BTreeMap::new()
        } else {
            self.engine
                .store
                .managed_activities_linked(&keys)
                .map_err(ProjectionError::SourceStorage)?
        };
        let mut batch = page;
        batch.extend(
            partners
                .into_iter()
                .filter(|(key, _)| !own.contains(key))
                .map(|(_, activity)| activity),
        );
        self.place(&batch, |activity| {
            own.contains(&(activity.connection(), activity.source_event_id().to_owned()))
        })
    }

    #[doc = r" Plans `batch` together and places the outcome of each activity `placed` selects."]
    fn place(
        &mut self,
        batch: &[ManagedBalanceActivity],
        placed: impl Fn(&ManagedBalanceActivity) -> bool,
    ) -> Result<(), ProjectionError> {
        let outcomes = plan_managed_balance_activities(batch, &self.known).map_err(
            ProjectionError::invalid_because("a stored managed-balance activity cannot be planned"),
        )?;
        for (activity, outcome) in batch.iter().zip(outcomes) {
            if placed(activity) {
                let plugin_id = self.plugin_ids.get(&activity.connection()).ok_or(
                    ProjectionError::InvalidRequest(
                        "managed-balance activity belongs to a connection without a plugin id",
                    ),
                )?;
                emit::outcome(
                    &self.rules,
                    plugin_id,
                    activity,
                    &outcome,
                    self.sorter,
                    self.issues,
                )?;
            }
        }
        Ok(())
    }
}

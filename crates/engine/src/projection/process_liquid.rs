#![doc = "Offline Liquid accounting from acquired output amounts and provider confirmations."]

use clams_journal::artifact::{DirtyUnits, UnitIssue};
use clams_ledger::ConnectionId;

use super::process::JournalSourceStatus;
use crate::{CancellationToken, Engine, ProjectionError, projection::PushJournal};

mod candidate;
mod candidates;
mod helpers;
use helpers::invalid;

#[doc = "Whether a Liquid connection has an archive to journal, and whether its scan finished."]
pub(super) enum Readiness {
    #[doc = "The connection has never synced, so it has no archive."]
    Missing(JournalSourceStatus),
    #[doc = "The scan stopped before covering the wallet scope; the stored transactions still journal."]
    Unfinished(Box<Resolved>),
    #[doc = "Offline imported transactions exist without a live scan; history coverage is unknown."]
    Imported(Box<Resolved>),
    #[doc = "The scan covered the whole wallet scope."]
    Ready(Box<Resolved>),
}

pub(super) struct Resolved {
    connection: ConnectionId,
}

impl Resolved {
    pub(super) fn candidate_count(
        &self,
        read: &crate::EngineRead<'_>,
    ) -> Result<u64, ProjectionError> {
        read.view()
            .liquid_archive_count(self.connection)
            .map_err(ProjectionError::SourceStorage)
    }
}

pub(super) fn readiness(
    read: &crate::EngineRead<'_>,
    connection: ConnectionId,
) -> Result<Readiness, ProjectionError> {
    let status = read
        .liquid_descriptor_sync_status(connection)
        .map_err(ProjectionError::invalid_because(
            "Liquid archive status is unavailable",
        ))?
        .ok_or(invalid("Liquid connection is unavailable"))?;
    if status.run_id.is_none() {
        return Ok(Readiness::Missing(JournalSourceStatus::NotSynced));
    }
    let resolved = Box::new(Resolved { connection });
    if status.complete {
        return Ok(Readiness::Ready(resolved));
    }
    let scanned = read
        .view()
        .liquid_archive_state(connection)
        .map_err(ProjectionError::SourceStorage)?
        .is_some_and(|state| state.tip_height.is_some());
    if scanned {
        Ok(Readiness::Unfinished(resolved))
    } else {
        Ok(Readiness::Imported(resolved))
    }
}

pub(super) fn prepare(
    engine: &Engine,
    connection: ConnectionId,
    sorter: &mut PushJournal<'_>,
    cancellation: &CancellationToken,
    dirty: Option<&DirtyUnits>,
) -> Result<Vec<UnitIssue>, ProjectionError> {
    let read = engine.read().map_err(ProjectionError::SourceStorage)?;
    if matches!(readiness(&read, connection)?, Readiness::Missing(_)) {
        return Ok(Vec::new());
    }
    let Some(genesis) = read
        .view()
        .liquid_genesis(connection)
        .map_err(ProjectionError::SourceStorage)?
    else {
        return Ok(Vec::new());
    };
    let owned = helpers::owned_scripts(&read, genesis)?;
    let wallets = owned
        .values()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let rules = helpers::rules(&read, &wallets)?;
    let bindings = helpers::bindings(&read, connection, genesis)?;
    let accounting = candidate::Accounting {
        read: &read,
        connection,
        network: genesis,
        owned: &owned,
        wallets: &wallets,
        rules: &rules,
        bindings: &bindings,
    };
    let mut issues = Vec::new();
    if let Some(dirty) = dirty {
        return candidates::changed(&accounting, dirty, sorter, cancellation);
    }
    let mut cursor = None;
    loop {
        let page = read
            .view()
            .liquid_archive_history(connection, cursor, clams_storage_sqlite::MAX_PAGE_ROWS)
            .map_err(ProjectionError::SourceStorage)?;
        let Some(last) = page.last() else {
            break;
        };
        cursor = Some((last.height, last.txid));
        issues.extend(candidates::page(&accounting, &page, sorter, cancellation)?);
    }
    Ok(issues)
}

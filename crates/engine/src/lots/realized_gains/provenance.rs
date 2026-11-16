#![doc = "Joins selected lot operations to their producing journals and live source annotations."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{AssetId, EntrySide, JournalId};
use clams_lots::{acquisition_journal_id, journal_evidence_id};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::journal::{JournalConnectionMetadata, JournalEvent};

use super::{RealizedGainsRow, RealizedGainsSource, ValuedDisposal};
use crate::lots::designations::DesignatedTimes;
use crate::lots::{LotsError, LotsRequest};
use crate::{EngineRead, effective_journal};

struct JournalSources {
    acquisition: RealizedGainsSource,
    disposal: RealizedGainsSource,
}

fn journal_ids(disposals: &[ValuedDisposal]) -> Result<BTreeSet<JournalId>, LotsError> {
    let mut ids = BTreeSet::new();
    for disposal in disposals {
        ids.insert(journal_evidence_id(disposal.gains.disposal().evidence())?.parse()?);
        for row in disposal.gains.rows() {
            if let Some(acquisition) = row.selection().source.acquisition()
                && let Some(id) = acquisition_journal_id(acquisition)?
            {
                ids.insert(id.parse()?);
            }
        }
    }
    Ok(ids)
}

fn source(
    event: &JournalEvent,
    request: &LotsRequest,
    side: EntrySide,
    connections: &BTreeMap<clams_ledger::ConnectionId, JournalConnectionMetadata>,
    assets: &BTreeSet<AssetId>,
) -> Result<RealizedGainsSource, LotsError> {
    let journal = effective_journal(event)?.ok_or_else(|| {
        StorageError::Corruption("selected lot source journal is excluded".to_owned())
    })?;
    let ids = journal
        .postings()
        .iter()
        .filter(|posting| {
            assets.contains(&posting.asset_id())
                && posting.side() == side
                && request.owned_accounts.contains(&posting.account_id())
        })
        .map(clams_ledger::Posting::connection_id)
        .collect::<BTreeSet<_>>();
    let connections = ids
        .into_iter()
        .map(|id| {
            connections.get(&id).cloned().ok_or_else(|| {
                StorageError::Corruption(format!(
                    "lot source connection {id} has no retained display metadata"
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(RealizedGainsSource::new(
        journal.id().clone(),
        event.metadata.event_id.clone(),
        event.metadata.note.clone(),
        connections,
    ))
}

pub(super) fn rows(
    read: &EngineRead<'_>,
    request: &LotsRequest,
    schedule: &clams_lots::PolicySchedule,
    disposals: &[ValuedDisposal],
    assets: &BTreeSet<AssetId>,
    designated: &DesignatedTimes,
) -> Result<Vec<RealizedGainsRow>, LotsError> {
    let ids = journal_ids(disposals)?.into_iter().collect::<Vec<_>>();
    let reader = read.journals(request.read_limits)?;
    let connections = reader
        .generation_connection_metadata()?
        .into_iter()
        .map(|connection| (connection.id, connection))
        .collect::<BTreeMap<_, _>>();
    let mut sources = BTreeMap::new();
    let batch_size = usize::try_from(request.read_limits.max_journals).unwrap_or(usize::MAX);
    for batch in ids.chunks(batch_size) {
        for item in reader.get_many(batch)? {
            let event = item.event.ok_or_else(|| {
                StorageError::Corruption(format!(
                    "lot source journal {} is absent from the selected generation",
                    item.requested_id
                ))
            })?;
            sources.insert(
                item.requested_id,
                JournalSources {
                    acquisition: source(&event, request, EntrySide::Debit, &connections, assets)?,
                    disposal: source(&event, request, EntrySide::Credit, &connections, assets)?,
                },
            );
        }
    }
    enrich(disposals, schedule, &sources, designated)
}

fn lookup<'sources>(
    sources: &'sources BTreeMap<JournalId, JournalSources>,
    id: &str,
) -> Result<&'sources JournalSources, LotsError> {
    sources.get(&id.parse::<JournalId>()?).ok_or_else(|| {
        StorageError::Corruption(format!("selected lot journal {id} has no source metadata")).into()
    })
}

fn enrich(
    disposals: &[ValuedDisposal],
    schedule: &clams_lots::PolicySchedule,
    sources: &BTreeMap<JournalId, JournalSources>,
    designated: &DesignatedTimes,
) -> Result<Vec<RealizedGainsRow>, LotsError> {
    let mut rows = Vec::new();
    for disposal in disposals {
        let origin = lookup(
            sources,
            journal_evidence_id(disposal.gains.disposal().evidence())?,
        )?;
        let method = schedule.at(disposal.gains.disposal().key().at()).method();
        let designated_at = designated
            .get(&(
                disposal.gains.disposal().key().id().clone(),
                disposal.gains.leg(),
            ))
            .copied();
        for row in disposal.gains.rows().iter().enumerate() {
            let acquisition = match row.1.selection().source.acquisition() {
                Some(acquisition) => acquisition_journal_id(acquisition)?,
                None => None,
            }
            .map(|id| lookup(sources, id).map(|source| source.acquisition.clone()))
            .transpose()?;
            rows.push(disposal.row(
                row,
                method,
                origin.disposal.clone(),
                acquisition,
                designated_at,
            ));
        }
    }
    Ok(rows)
}

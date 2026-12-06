#![doc = "Joins selected lot operations to their producing journals and live source annotations."]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use clams_ledger::{AssetId, ConnectionId, EntrySide, JournalId};
use clams_lots::{acquisition_journal_id, journal_evidence_id};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::journal::{JournalConnectionMetadata, JournalEvent};

use super::{RealizedGainsRow, RealizedGainsSource, ValuedDisposal};
use crate::lots::designations::DesignatedTimes;
use crate::lots::folded::JournalSourceFacts;
use crate::lots::{LotsError, LotsRequest};
use crate::{EngineRead, effective_journal};

#[doc = "Maximum journal IDs fetched per provenance batch so memory stays bounded per chunk."]
const PROVENANCE_BATCH_SIZE: usize = 256;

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

fn resolve_connections(
    ids: &[ConnectionId],
    connections: &BTreeMap<ConnectionId, JournalConnectionMetadata>,
) -> Result<Vec<JournalConnectionMetadata>, LotsError> {
    ids.iter()
        .map(|id| {
            connections.get(id).cloned().ok_or_else(|| {
                StorageError::Corruption(format!(
                    "lot source connection {id} has no retained display metadata"
                ))
                .into()
            })
        })
        .collect()
}

fn from_facts(
    id: &JournalId,
    facts: &JournalSourceFacts,
    connections: &BTreeMap<ConnectionId, JournalConnectionMetadata>,
) -> Result<JournalSources, LotsError> {
    let debit = resolve_connections(&facts.debit_connections, connections)?;
    let credit = resolve_connections(&facts.credit_connections, connections)?;
    Ok(JournalSources {
        acquisition: RealizedGainsSource::new(
            id.clone(),
            facts.event_id.clone(),
            facts.kind.clone(),
            facts.note.clone(),
            facts.tags.clone(),
            debit,
        ),
        disposal: RealizedGainsSource::new(
            id.clone(),
            facts.event_id.clone(),
            facts.kind.clone(),
            facts.note.clone(),
            facts.tags.clone(),
            credit,
        ),
    })
}

fn source(
    event: &JournalEvent,
    request: &LotsRequest,
    side: EntrySide,
    connections: &BTreeMap<ConnectionId, JournalConnectionMetadata>,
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
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    Ok(RealizedGainsSource::new(
        journal.id().clone(),
        event.metadata.event_id.clone(),
        event.kind.clone(),
        event.metadata.note.clone(),
        event.metadata.tags.clone(),
        resolve_connections(&ids, connections)?,
    ))
}

pub(super) fn rows(
    read: &EngineRead<'_>,
    request: &LotsRequest,
    schedule: &clams_lots::PolicySchedule,
    disposals: &[ValuedDisposal],
    assets: &BTreeSet<AssetId>,
    captured: &HashMap<JournalId, JournalSourceFacts>,
    designated: &DesignatedTimes,
) -> Result<Vec<RealizedGainsRow>, LotsError> {
    let ids = journal_ids(disposals)?;
    let reader = read.journals(request.read_limits)?;
    let connections = reader
        .generation_connection_metadata()?
        .into_iter()
        .map(|connection| (connection.id, connection))
        .collect::<BTreeMap<_, _>>();
    let mut sources = HashMap::with_capacity(ids.len());
    let mut missing = Vec::new();
    for id in ids {
        if let Some(facts) = captured.get(&id) {
            let built = from_facts(&id, facts, &connections)?;
            sources.insert(id, built);
        } else {
            missing.push(id);
        }
    }
    let batch_size = usize::try_from(request.read_limits.max_journals)
        .unwrap_or(PROVENANCE_BATCH_SIZE)
        .clamp(1, PROVENANCE_BATCH_SIZE);
    for batch in missing.chunks(batch_size) {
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
    sources: &'sources HashMap<JournalId, JournalSources>,
    id: &str,
) -> Result<&'sources JournalSources, LotsError> {
    sources.get(&id.parse::<JournalId>()?).ok_or_else(|| {
        StorageError::Corruption(format!("selected lot journal {id} has no source metadata")).into()
    })
}

fn enrich(
    disposals: &[ValuedDisposal],
    schedule: &clams_lots::PolicySchedule,
    sources: &HashMap<JournalId, JournalSources>,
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
        let expenses = allocate_row_expenses(disposal)?;
        for (row, expense) in disposal.gains.rows().iter().enumerate().zip(expenses) {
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
                expense,
            )?);
        }
    }
    Ok(rows)
}

fn allocate_row_expenses(
    disposal: &ValuedDisposal,
) -> Result<Vec<Option<clams_ledger::Amount>>, LotsError> {
    let count = disposal.gains.rows().len();
    let Some(total_expense) = disposal.selling_expense else {
        return Ok(vec![None; count]);
    };
    let total_quantity = disposal.gains.disposal().quantity();
    let mut cumulative = clams_ledger::Amount::from_msats(0);
    let mut allocated = clams_ledger::Amount::zero(total_expense.precision())?;
    let mut shares = Vec::with_capacity(count);
    for row in disposal.gains.rows() {
        cumulative = cumulative.checked_add(row.selection().quantity)?;
        let (through, _) = total_expense.split_proportional_floor(cumulative, total_quantity)?;
        let share = through.checked_sub(allocated)?;
        allocated = through;
        shares.push((!share.value().is_zero()).then_some(share));
    }
    Ok(shares)
}

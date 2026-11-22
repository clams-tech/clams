#![doc = r" Counts the records, journals and issues of each selected source and settles its final status."]

use super::select::{Bitcoin, Records, Row, Selection};
use crate::projection::process::{
    JournalSource, JournalSourceCoverage, JournalSourceOutcome, JournalSourcePending,
    JournalSourceStatus,
};
use crate::projection::process_bitcoin::{self, BitcoinTally, Source};
use crate::{Engine, EngineRead, ProjectionError};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::{
    ISSUE_CODE_LIGHTNING_FAILED, ISSUE_CODE_LIGHTNING_NEEDS_REVIEW, IssueCounts,
    UNIT_KIND_BITCOIN_TX, UNIT_KIND_LIGHTNING_HASH, UNIT_KIND_LIGHTNING_RECORD,
    UNIT_KIND_LIQUID_TRANSACTION, UNIT_KIND_MANAGED_BALANCE,
};
use std::collections::BTreeMap;

const OVERFLOW: ProjectionError = ProjectionError::InvalidRequest("source count overflow");

pub(super) fn fill(
    engine: &Engine,
    read: &EngineRead<'_>,
    selection: Selection,
) -> Result<Vec<JournalSourceOutcome>, ProjectionError> {
    let Selection {
        statement_connections,
        mut rows,
    } = selection;
    let issues = engine
        .store
        .issue_counts()
        .map_err(ProjectionError::SourceStorage)?;
    let mut sources = Vec::new();
    for row in &mut rows {
        match row.bitcoin.replace(Bitcoin::Counted) {
            Some(Bitcoin::Source(source)) => sources.push(*source),
            Some(Bitcoin::CoreLnNative) => {
                if let Some(id) = row.outcome.connection_id {
                    sources.push(Source::capture(engine, id, ConnectionKind::CoreLn)?);
                }
            }
            Some(Bitcoin::Counted) | None => row.bitcoin = None,
        }
    }
    let bitcoin = process_bitcoin::record_counts(engine, sources)?;
    for row in &mut rows {
        count_row(engine, read, row, &issues, &bitcoin)?;
    }
    let mut sets = engine
        .store
        .journals_by_connections()
        .map_err(ProjectionError::SourceStorage)?;
    let stored_journals = sets
        .values()
        .try_fold(0_u64, |total, count| total.checked_add(*count))
        .ok_or(OVERFLOW)?;
    if rows
        .iter()
        .any(|row| row.outcome.source == JournalSource::LightningCsv)
    {
        let statements = engine
            .store
            .statement_journals_by_connections()
            .map_err(ProjectionError::SourceStorage)?;
        for (connections, count) in &statements {
            let total = sets.get_mut(connections).ok_or(OVERFLOW)?;
            *total = total.checked_sub(*count).ok_or(OVERFLOW)?;
        }
        attribute_journals(&statement_connections, &mut rows, &statements, true)?;
    }
    attribute_journals(&statement_connections, &mut rows, &sets, false)?;
    let mut outcomes: Vec<_> = rows.into_iter().map(|row| row.outcome).collect();
    let attributed = outcomes
        .iter()
        .try_fold((0_u64, 0_u64), |(journals, issues), outcome| {
            Some((
                journals.checked_add(outcome.journal_count)?,
                issues.checked_add(outcome.issue_count)?,
            ))
        })
        .ok_or(OVERFLOW)?;
    let (journals, remaining_issues) = stored_journals
        .checked_sub(attributed.0)
        .zip(issues.total.checked_sub(attributed.1))
        .ok_or(ProjectionError::InvalidRequest(
            "source rows claim more journals or issues than the root holds",
        ))?;
    if journals != 0 || remaining_issues != 0 {
        outcomes.push(JournalSourceOutcome {
            source: JournalSource::Unattributed,
            connection_id: None,
            status: if remaining_issues == 0 {
                JournalSourceStatus::Journaled
            } else {
                JournalSourceStatus::NeedsReview
            },
            record_count: 0,
            journal_count: journals,
            issue_count: remaining_issues,
            coverage: JournalSourceCoverage::Partial,
            pending: JournalSourcePending::None,
        });
    }
    Ok(outcomes)
}

fn owned_issues(
    issues: &IssueCounts,
    id: ConnectionId,
    kinds: &[i64],
    codes: Option<&[i64]>,
) -> u64 {
    issues
        .owned
        .range((id, i64::MIN, i64::MIN)..=(id, i64::MAX, i64::MAX))
        .filter(|((_, kind, code), _)| {
            kinds.contains(kind) && codes.is_none_or(|codes| codes.contains(code))
        })
        .map(|(_, count)| *count)
        .sum()
}

fn count_row(
    engine: &Engine,
    read: &EngineRead<'_>,
    row: &mut Row,
    issues: &IssueCounts,
    bitcoin: &BitcoinTally,
) -> Result<(), ProjectionError> {
    let Some(id) = row.outcome.connection_id else {
        row.outcome.issue_count = issues.statement_events;
        if row.outcome.issue_count != 0 {
            row.outcome.status = JournalSourceStatus::NeedsReview;
        }
        return Ok(());
    };
    let counted = row.bitcoin.is_some();
    if matches!(row.records, Records::None) && !counted && row.liquid.is_none() {
        return Ok(());
    }
    let record_kinds = [
        UNIT_KIND_LIGHTNING_HASH,
        UNIT_KIND_LIGHTNING_RECORD,
        UNIT_KIND_MANAGED_BALANCE,
    ];
    let record_issues = owned_issues(issues, id, &record_kinds, None);
    let review_codes = [
        ISSUE_CODE_LIGHTNING_NEEDS_REVIEW,
        ISSUE_CODE_LIGHTNING_FAILED,
    ];
    let mut review = owned_issues(issues, id, &record_kinds, Some(&review_codes)) != 0;
    let mut records = match &row.records {
        Records::None => 0,
        Records::Archive(plan) => {
            crate::projection::lightning_units::archive_records(engine, plan)?
        }
        Records::Nwc => engine
            .store
            .nwc_transaction_count(id)
            .map_err(ProjectionError::SourceStorage)?,
        Records::Phoenixd => engine
            .store
            .phoenixd_payment_count(id)
            .map_err(ProjectionError::SourceStorage)?,
        Records::Plugin => {
            review |= owned_issues(issues, id, &[UNIT_KIND_MANAGED_BALANCE], None) != 0;
            engine
                .store
                .plugin_record_count(id)
                .map_err(ProjectionError::SourceStorage)?
        }
    };
    let mut total = record_issues;
    if counted {
        let onchain = owned_issues(issues, id, &[UNIT_KIND_BITCOIN_TX], None)
            .checked_add(bitcoin.sole_source_issues(id, &issues.unowned_onchain))
            .ok_or(OVERFLOW)?;
        review |= onchain != 0;
        total = total.checked_add(onchain).ok_or(OVERFLOW)?;
        records = records.checked_add(bitcoin.records(id)).ok_or(OVERFLOW)?;
    }
    if let Some(resolved) = row.liquid.as_ref() {
        let liquid = owned_issues(issues, id, &[UNIT_KIND_LIQUID_TRANSACTION], None);
        review |= liquid != 0;
        total = total.checked_add(liquid).ok_or(OVERFLOW)?;
        records = resolved.candidate_count(read)?;
    }
    row.outcome.record_count = records;
    row.outcome.issue_count = total;
    row.outcome.status = row.outcome.pending.status(review);
    Ok(())
}

#[doc = r" Counts each journal once, under the first of its connections in departure order that has a"]
#[doc = r" source row: the connection value leaves, so a transfer belongs to the wallet it left."]
fn attribute_journals(
    statement_connections: &[ConnectionId],
    rows: &mut [Row],
    sets: &BTreeMap<Vec<ConnectionId>, u64>,
    statement_units: bool,
) -> Result<(), ProjectionError> {
    let mut index: BTreeMap<ConnectionId, usize> = statement_connections
        .iter()
        .map(|connection| (*connection, 0))
        .collect();
    for (position, row) in rows.iter().enumerate() {
        if let Some(connection) = row.outcome.connection_id {
            if !statement_units && row.outcome.source == JournalSource::LightningCsv {
                index.insert(connection, position);
            } else {
                index.entry(connection).or_insert(position);
            }
        }
    }
    for (connections, count) in sets {
        let owner = connections
            .iter()
            .find_map(|connection| index.get(connection).copied())
            .and_then(|position| rows.get_mut(position));
        if let Some(row) = owner {
            row.outcome.journal_count = row
                .outcome
                .journal_count
                .checked_add(*count)
                .ok_or(OVERFLOW)?;
        }
    }
    Ok(())
}

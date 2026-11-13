#![doc = "Scans journals once, projecting each network's movements and calendar samples."]

use super::{
    BalanceHistoryReadError, BalanceHistoryReceipt, NetworkBalanceHistory,
    PreparedBalanceHistoryRead, check_cancelled,
};
use crate::{
    CancellationToken, EngineJournalRead,
    balance_sheet::{evidence, networks::partition},
    effective_journal,
};
use chrono::{DateTime, TimeDelta, Utc};
use clams_chart::ChartOfAccounts;
use clams_ledger::{
    ConnectionId, JournalGroup,
    balances::{BalanceBasis, BalanceKey, BalanceMovement, JournalCoverage},
};
use clams_reports::{
    account_balances::{AccountBalanceMetadata, PostingSelection},
    balance_history::{BalanceHistoryProjector, BalanceHistorySample},
};
use clams_storage_sqlite::api::journal::JournalReportQuery;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

struct NetworkHistory<'a> {
    projector: BalanceHistoryProjector<'a>,
    samples: Vec<BalanceHistorySample>,
}

pub(super) fn calculate(
    prepared: &PreparedBalanceHistoryRead<'_, '_>,
    chart: &ChartOfAccounts,
    metadata: &AccountBalanceMetadata,
    cancellation: &CancellationToken,
) -> Result<BalanceHistoryReceipt, BalanceHistoryReadError> {
    let evidence = evidence::load(prepared.read, &prepared.generation, cancellation)?;
    let reader = EngineJournalRead::open(prepared.read, prepared.request.read_limits)?;
    let authority = reader
        .generation_connection_metadata()?
        .into_iter()
        .map(|connection| {
            (
                connection.id,
                connection
                    .network
                    .unwrap_or_else(|| clams_reports::UNSCOPED_NETWORK.to_owned()),
            )
        })
        .collect::<BTreeMap<ConnectionId, String>>();
    let mut labels = authority.values().cloned().collect::<BTreeSet<_>>();
    if labels.is_empty() {
        labels.insert(clams_reports::UNSCOPED_NETWORK.to_owned());
    }
    let mut networks = BTreeMap::new();
    for label in labels {
        networks.insert(
            label.clone(),
            history(prepared, chart, metadata, evidence.coverage)?,
        );
    }
    let mut query = query(prepared);
    let mut cutoffs = prepared.schedule.cutoffs();
    let mut scanned = 0_u64;
    let mut excluded = 0_u64;
    loop {
        check_cancelled(cancellation)?;
        let page = reader.report_page(&query)?;
        for event in page.items {
            check_cancelled(cancellation)?;
            scanned = increment(scanned)?;
            sample_before(
                &mut networks,
                &mut cutoffs,
                Some(event.journal.timestamp()),
                cancellation,
            )?;
            let Some(journal) = effective_journal(&event)? else {
                excluded = increment(excluded)?;
                continue;
            };
            let selected = movements(&journal, prepared.request.postings, chart);
            for part in partition(&authority, selected, BalanceBasis::Inception) {
                let network = match networks.entry(part.network.clone()) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let mut network = history(prepared, chart, metadata, evidence.coverage)?;
                        let sampled = prepared
                            .schedule
                            .cutoffs()
                            .len()
                            .checked_sub(cutoffs.len())
                            .ok_or(clams_reports::balance_history::BalanceHistoryError::Ledger(
                                clams_ledger::balances::BalanceError::CountOverflow,
                            ))?;
                        for cutoff in prepared.schedule.cutoffs().iter().take(sampled) {
                            network.samples.push(network.projector.sample(*cutoff)?);
                        }
                        entry.insert(network)
                    }
                };
                network.projector.push_movements(
                    journal.timestamp(),
                    journal.id(),
                    &part.movements,
                )?;
            }
        }
        query.after = page.next;
        if query.after.is_none() {
            break;
        }
    }
    sample_before(&mut networks, &mut cutoffs, None, cancellation)?;
    let networks = networks
        .into_iter()
        .map(|(network, history)| {
            history.projector.finish()?;
            Ok(NetworkBalanceHistory {
                network,
                samples: history.samples,
            })
        })
        .collect::<Result<Vec<_>, BalanceHistoryReadError>>()?;
    check_cancelled(cancellation)?;
    Ok(BalanceHistoryReceipt {
        networks,
        generation: prepared.generation.clone(),
        root_revision: prepared.read.root_info()?.data_revision,
        scanned_journals: scanned,
        excluded_journals: excluded,
        issue_evidence_complete: evidence.complete,
        issues: evidence.issues,
    })
}

fn query(prepared: &PreparedBalanceHistoryRead<'_, '_>) -> JournalReportQuery {
    JournalReportQuery {
        time_to: prepared
            .request
            .to
            .checked_add_signed(TimeDelta::nanoseconds(1)),
        ..Default::default()
    }
}

fn history<'a>(
    prepared: &PreparedBalanceHistoryRead<'_, '_>,
    chart: &'a ChartOfAccounts,
    metadata: &'a AccountBalanceMetadata,
    coverage: JournalCoverage,
) -> Result<NetworkHistory<'a>, BalanceHistoryReadError> {
    Ok(NetworkHistory {
        projector: BalanceHistoryProjector::try_new(
            chart,
            metadata,
            BalanceBasis::Inception,
            coverage,
            prepared.request.options,
        )?,
        samples: Vec::new(),
    })
}

fn sample_before(
    networks: &mut BTreeMap<String, NetworkHistory<'_>>,
    cutoffs: &mut &[DateTime<Utc>],
    before: Option<DateTime<Utc>>,
    cancellation: &CancellationToken,
) -> Result<(), BalanceHistoryReadError> {
    while let Some((cutoff, rest)) = cutoffs.split_first() {
        if before.is_some_and(|time| *cutoff >= time) {
            break;
        }
        check_cancelled(cancellation)?;
        for history in networks.values_mut() {
            history.samples.push(history.projector.sample(*cutoff)?);
        }
        *cutoffs = rest;
    }
    Ok(())
}

fn movements(
    journal: &JournalGroup,
    postings: PostingSelection,
    chart: &ChartOfAccounts,
) -> Vec<BalanceMovement> {
    journal
        .postings()
        .iter()
        .map(|posting| BalanceMovement {
            key: BalanceKey::new(
                posting.account_id(),
                posting.asset_id(),
                posting.connection_id(),
            ),
            side: posting.side(),
            amount: posting.amount(),
        })
        .filter(|movement| postings.includes(chart, movement.key))
        .collect()
}

fn increment(count: u64) -> Result<u64, clams_storage_sqlite::api::StorageError> {
    count.checked_add(1).ok_or_else(|| {
        clams_storage_sqlite::api::StorageError::InvalidInput(
            "balance history journal count overflow".to_owned(),
        )
    })
}

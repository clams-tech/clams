#![doc = "Scans postings once into calendar cutoff buckets, projecting each network's history without decoding journals."]

use super::{
    BalanceHistoryReadError, BalanceHistoryReceipt, NetworkBalanceHistory,
    PreparedBalanceHistoryRead, check_cancelled,
};
use crate::{
    CancellationToken, EngineJournalRead,
    balance_sheet::{evidence, networks::partition},
};
use clams_chart::ChartOfAccounts;
use clams_ledger::{
    ConnectionId, JournalId,
    balances::{BalanceBasis, BalanceKey, BalanceMovement, JournalCoverage},
};
use clams_reports::{
    account_balances::{AccountBalanceMetadata, PostingSelection},
    balance_history::{BalanceHistoryProjector, BalanceHistorySample},
};
use clams_storage_sqlite::api::journal::{JournalMovement, JournalWindow};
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
    let authority = evidence::build_connection_networks(prepared.read, &reader, &evidence.issues)?;
    let mut by_network = BTreeMap::<String, BTreeSet<ConnectionId>>::new();
    for (&conn_id, label) in &authority {
        by_network.entry(label.clone()).or_default().insert(conn_id);
    }
    if by_network.is_empty() {
        by_network.insert(clams_reports::UNSCOPED_NETWORK.to_owned(), BTreeSet::new());
    }
    let mut networks = BTreeMap::new();
    for (label, conns) in &by_network {
        let net_issues = evidence::issues_for_network(&evidence.issues, &authority, label);
        let net_cov = evidence::network_coverage(
            prepared.read,
            &prepared.generation,
            conns,
            &net_issues,
            false,
            evidence.complete,
        )?;
        networks.insert(label.clone(), history(prepared, chart, metadata, net_cov)?);
    }
    let cutoffs = prepared.schedule.cutoffs();
    let window = JournalWindow {
        time_from: None,
        time_to: prepared.request.to,
    };
    let counts = reader.window_counts(&window)?;
    let buckets = reader.window_buckets(cutoffs)?;
    for (index, (cutoff, bucket)) in cutoffs.iter().zip(buckets).enumerate() {
        check_cancelled(cancellation)?;
        let selected = bucket_movements(bucket, prepared.request.postings, chart);
        if !selected.is_empty() {
            let bucket_id =
                JournalId::new(&format!("balance-history:bucket:{index}")).map_err(|error| {
                    clams_storage_sqlite::api::StorageError::Corruption(format!(
                        "invalid balance-history bucket id: {error}"
                    ))
                })?;
            for part in partition(&authority, selected, BalanceBasis::Inception) {
                let network = match networks.entry(part.network.clone()) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let conns = part
                            .movements
                            .iter()
                            .map(|movement| movement.key.connection_id())
                            .collect();
                        let net_issues = evidence::issues_for_network(
                            &evidence.issues,
                            &authority,
                            &part.network,
                        );
                        let net_cov = evidence::network_coverage(
                            prepared.read,
                            &prepared.generation,
                            &conns,
                            &net_issues,
                            false,
                            evidence.complete,
                        )?;
                        let mut network = history(prepared, chart, metadata, net_cov)?;
                        for earlier in cutoffs.iter().take(index) {
                            network.samples.push(network.projector.sample(*earlier)?);
                        }
                        entry.insert(network)
                    }
                };
                network
                    .projector
                    .push_movements(*cutoff, &bucket_id, &part.movements)?;
            }
        }
        for history in networks.values_mut() {
            history.samples.push(history.projector.sample(*cutoff)?);
        }
    }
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
        scanned_journals: counts.journals,
        excluded_journals: counts.excluded,
        issue_evidence_complete: evidence.complete,
        issues: evidence.issues,
    })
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

fn bucket_movements(
    movements: Vec<JournalMovement>,
    postings: PostingSelection,
    chart: &ChartOfAccounts,
) -> Vec<BalanceMovement> {
    movements
        .into_iter()
        .map(|movement| BalanceMovement {
            key: BalanceKey::new(movement.account_id, movement.asset_id, movement.instrument),
            side: movement.side,
            amount: movement.amount,
        })
        .filter(|movement| postings.includes(chart, movement.key))
        .collect()
}

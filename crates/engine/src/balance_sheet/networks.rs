#![doc = r" Partitions connection movements before independent network balance accumulation."]

use std::collections::{BTreeMap, BTreeSet};

use clams_chart::ChartOfAccounts;
use clams_ledger::ConnectionId;
use clams_ledger::balances::{
    BalanceBasis, BalanceMovement, BalanceStream, BalanceStreamSummary, JournalCoverage,
    OpeningBalanceEntry, OpeningBalances,
};
use clams_reports::account_balances::AccountBalanceMetadata;
use clams_reports::balance_sheet::build_balance_sheet_report;
use clams_storage_sqlite::api::JournalIssue;

use super::{
    BalanceSheetGrouping, BalanceSheetReadError, BalanceSheetReceipt, NetworkBalanceSheet,
    PreparedBalanceSheetRead, check_cancelled, evidence,
};
use crate::{CancellationToken, EngineJournalRead};

#[doc = "Compatible environment tier ordering: mainnet before testnet before regtest."]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum TierOrder {
    Mainnet,
    Testnet,
    Regtest,
}

impl TierOrder {
    fn of(network: &str) -> Self {
        match network {
            "bitcoin" | "liquid" | "unscoped" => Self::Mainnet,
            "testnet" | "testnet4" | "signet" | "liquid-testnet" => Self::Testnet,
            _ => Self::Regtest,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet => "testnet",
            Self::Regtest => "regtest",
        }
    }
}

pub(crate) struct Partition {
    pub(crate) network: String,
    pub(crate) included_networks: BTreeSet<String>,
    pub(crate) movements: Vec<BalanceMovement>,
    opening: Vec<OpeningBalanceEntry>,
}

pub(super) fn calculate(
    prepared: &PreparedBalanceSheetRead<'_, '_, '_>,
    chart: &ChartOfAccounts,
    metadata: &AccountBalanceMetadata,
    cancellation: &CancellationToken,
) -> Result<BalanceSheetReceipt, BalanceSheetReadError> {
    let request = &prepared.request;
    let evidence = evidence::load(prepared.read, &prepared.generation, cancellation)?;
    let reader = EngineJournalRead::open(prepared.read, request.read_limits)?;
    let (mut movements, scanned, excluded) = prepared.movements(&reader, cancellation)?;
    movements.retain(|movement| request.postings.includes(chart, movement.key));
    let networks = evidence::build_connection_networks(prepared.read, &reader, &evidence.issues)?;
    let partitions = partition_with_grouping(&networks, movements, request.basis, request.grouping);
    let mut reports = Vec::new();
    let mut summary =
        BalanceStreamSummary::new(scanned.checked_sub(excluded).ok_or_else(overflow)?, 0, 0, 0);
    for partition in partitions {
        check_cancelled(cancellation)?;
        let partition_issues = evidence::issues_for_networks(
            &evidence.issues,
            &networks,
            &partition.included_networks,
        );
        let (report, stream) = build(
            partition,
            prepared,
            chart,
            metadata,
            &evidence,
            partition_issues,
        )?;
        summary.samples = summary
            .samples
            .checked_add(stream.samples)
            .ok_or_else(overflow)?;
        summary.emitted_rows = summary
            .emitted_rows
            .checked_add(stream.emitted_rows)
            .ok_or_else(overflow)?;
        summary.balance_keys = summary
            .balance_keys
            .checked_add(stream.balance_keys)
            .ok_or_else(overflow)?;
        reports.push(report);
    }
    Ok(BalanceSheetReceipt {
        networks: reports,
        generation: prepared.generation.clone(),
        root_revision: prepared.read.root_info()?.data_revision,
        stream: summary,
        scanned_journals: scanned,
        excluded_journals: excluded,
        issues: evidence.issues,
        issue_evidence_complete: evidence.complete,
    })
}

pub(crate) fn partition(
    networks: &BTreeMap<ConnectionId, String>,
    movements: Vec<BalanceMovement>,
    basis: BalanceBasis<'_>,
) -> Vec<Partition> {
    partition_with_grouping(networks, movements, basis, BalanceSheetGrouping::ByNetwork)
}

fn partition_with_grouping(
    networks: &BTreeMap<ConnectionId, String>,
    movements: Vec<BalanceMovement>,
    basis: BalanceBasis<'_>,
    grouping: BalanceSheetGrouping,
) -> Vec<Partition> {
    match grouping {
        BalanceSheetGrouping::ByNetwork => {
            collect_partitions(networks, movements, basis, str::to_owned)
                .into_values()
                .collect()
        }
        BalanceSheetGrouping::Tier => collect_partitions(networks, movements, basis, TierOrder::of)
            .into_iter()
            .map(|(tier, mut part)| {
                part.network = if part.included_networks.len() == 1 {
                    part.included_networks
                        .iter()
                        .next()
                        .cloned()
                        .unwrap_or_else(|| tier.as_str().to_owned())
                } else {
                    tier.as_str().to_owned()
                };
                part
            })
            .collect(),
    }
}

fn collect_partitions<K: Ord>(
    networks: &BTreeMap<ConnectionId, String>,
    movements: Vec<BalanceMovement>,
    basis: BalanceBasis<'_>,
    key_of: impl Fn(&str) -> K,
) -> BTreeMap<K, Partition> {
    let mut partitions = BTreeMap::<K, Partition>::new();
    let resolve = |id: ConnectionId| {
        networks
            .get(&id)
            .map_or(clams_reports::UNSCOPED_NETWORK, String::as_str)
    };
    for movement in movements {
        let network = resolve(movement.key.connection_id());
        insert_partition(&mut partitions, key_of(network), network)
            .movements
            .push(movement);
    }
    if let BalanceBasis::Opening(opening) = basis {
        for entry in opening.entries() {
            let network = resolve(entry.key().connection_id());
            insert_partition(&mut partitions, key_of(network), network)
                .opening
                .push(*entry);
        }
    }
    if partitions.is_empty() {
        let unscoped = clams_reports::UNSCOPED_NETWORK;
        insert_partition(&mut partitions, key_of(unscoped), unscoped);
    }
    partitions
}

fn insert_partition<'a, K: Ord>(
    partitions: &'a mut BTreeMap<K, Partition>,
    key: K,
    network: &str,
) -> &'a mut Partition {
    let entry = partitions.entry(key).or_insert_with(|| Partition {
        network: network.to_owned(),
        included_networks: BTreeSet::new(),
        movements: Vec::new(),
        opening: Vec::new(),
    });
    entry.included_networks.insert(network.to_owned());
    entry
}

fn build(
    partition: Partition,
    prepared: &PreparedBalanceSheetRead<'_, '_, '_>,
    chart: &ChartOfAccounts,
    metadata: &AccountBalanceMetadata,
    evidence: &evidence::Evidence,
    issues: Vec<JournalIssue>,
) -> Result<(NetworkBalanceSheet, BalanceStreamSummary), BalanceSheetReadError> {
    let request = &prepared.request;
    let opening = match request.basis {
        BalanceBasis::Opening(original) => Some(OpeningBalances::try_new(
            original.reference().clone(),
            original.as_of(),
            partition.opening.clone(),
        )?),
        BalanceBasis::Inception | BalanceBasis::Unknown | _ => None,
    };
    let basis = match &opening {
        Some(opening) => BalanceBasis::Opening(opening),
        None => request.basis,
    };
    let mut warnings =
        super::warnings::partial_source_warnings(prepared.read, &partition, metadata)?;
    let partition_connections: BTreeSet<ConnectionId> = partition
        .movements
        .iter()
        .map(|movement| movement.key.connection_id())
        .collect();
    let initial_coverage = evidence::network_coverage(
        prepared.read,
        &prepared.generation,
        &partition_connections,
        &issues,
        !warnings.is_empty(),
        evidence.complete,
    )?;
    let (mut projection, mut summary) =
        project(basis, initial_coverage, &partition.movements, request.as_of)?;
    if request.from.is_none() {
        let negative =
            super::warnings::negative_owned_balance_warnings(&projection, chart, metadata)?;
        if !negative.is_empty() {
            warnings.extend(negative);
            if initial_coverage == JournalCoverage::Complete {
                (projection, summary) = project(
                    basis,
                    JournalCoverage::Partial,
                    &partition.movements,
                    request.as_of,
                )?;
            }
        }
    }
    let report = build_balance_sheet_report(&projection, chart, metadata, request.account_options)?;
    Ok((
        NetworkBalanceSheet {
            network: partition.network,
            included_networks: partition.included_networks.into_iter().collect(),
            report,
            warnings,
            issues,
        },
        summary,
    ))
}

fn project(
    basis: BalanceBasis<'_>,
    coverage: JournalCoverage,
    movements: &[BalanceMovement],
    as_of: clams_ledger::Timestamp,
) -> Result<
    (
        clams_ledger::balances::BalanceProjection,
        BalanceStreamSummary,
    ),
    BalanceSheetReadError,
> {
    let mut stream = BalanceStream::try_new(basis, coverage)?;
    stream.push_movements(0, movements)?;
    let projection = stream.sample(as_of)?;
    let summary = stream.finish()?;
    Ok((projection, summary))
}

fn overflow() -> BalanceSheetReadError {
    clams_storage_sqlite::api::StorageError::InvalidInput(
        "network report counts overflowed".to_owned(),
    )
    .into()
}

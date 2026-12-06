#![doc = r" Partitions connection movements before independent network balance accumulation."]

use std::collections::{BTreeMap, BTreeSet};

use clams_chart::ChartOfAccounts;
use clams_journal::artifact::ArtifactCoverage;
use clams_ledger::ConnectionId;
use clams_ledger::balances::{
    BalanceBasis, BalanceMovement, BalanceStream, BalanceStreamSummary, JournalCoverage,
    OpeningBalanceEntry, OpeningBalances,
};
use clams_reports::account_balances::AccountBalanceMetadata;
use clams_reports::balance_sheet::build_balance_sheet_report;
use clams_storage_sqlite::api::{JournalIssue, catalogue::ConnectionSettings};

use super::{
    BalanceSheetReadError, BalanceSheetReceipt, NetworkBalanceSheet, PreparedBalanceSheetRead,
    check_cancelled, evidence,
};
use crate::{CancellationToken, EngineJournalRead, EngineRead, JournalSourceCoverage};

pub(crate) struct Partition {
    pub(crate) network: String,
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
    let connections = reader.generation_connection_metadata()?;
    let mut networks = connections
        .into_iter()
        .map(|connection| {
            (
                connection.id,
                connection
                    .network
                    .unwrap_or_else(|| clams_reports::UNSCOPED_NETWORK.to_owned()),
            )
        })
        .collect::<BTreeMap<_, _>>();
    for issue in &evidence.issues {
        if let Some(conn_id) = issue.connection_id
            && !networks.contains_key(&conn_id)
            && let Some(network) = resolve_connection_network(prepared.read, conn_id)?
        {
            networks.insert(conn_id, network);
        }
    }
    let partitions = partition(&networks, movements, request.basis);
    let mut reports = Vec::new();
    let mut summary =
        BalanceStreamSummary::new(scanned.checked_sub(excluded).ok_or_else(overflow)?, 0, 0, 0);
    for partition in partitions {
        check_cancelled(cancellation)?;
        let partition_issues = issues_for_network(&evidence.issues, &networks, &partition.network);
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
    let mut partitions = BTreeMap::<String, Partition>::new();
    for movement in movements {
        let network = networks
            .get(&movement.key.connection_id())
            .map_or(clams_reports::UNSCOPED_NETWORK, String::as_str);
        group(&mut partitions, network).movements.push(movement);
    }
    if let BalanceBasis::Opening(opening) = basis {
        for entry in opening.entries() {
            let network = networks
                .get(&entry.key().connection_id())
                .map_or(clams_reports::UNSCOPED_NETWORK, String::as_str);
            group(&mut partitions, network).opening.push(*entry);
        }
    }
    if partitions.is_empty() {
        group(&mut partitions, clams_reports::UNSCOPED_NETWORK);
    }
    partitions.into_values().collect()
}

fn group<'a>(partitions: &'a mut BTreeMap<String, Partition>, network: &str) -> &'a mut Partition {
    partitions
        .entry(network.to_owned())
        .or_insert_with(|| Partition {
            network: network.to_owned(),
            movements: Vec::new(),
            opening: Vec::new(),
        })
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
    let initial_coverage =
        network_coverage(prepared, &partition, &issues, &warnings, evidence.complete)?;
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
            report,
            warnings,
            issues,
        },
        summary,
    ))
}

fn issues_for_network(
    all_issues: &[JournalIssue],
    networks: &BTreeMap<ConnectionId, String>,
    target_network: &str,
) -> Vec<JournalIssue> {
    all_issues
        .iter()
        .filter(
            |issue| match issue.connection_id.and_then(|id| networks.get(&id)) {
                Some(network) => network == target_network,
                None => true,
            },
        )
        .cloned()
        .collect()
}

fn network_coverage(
    prepared: &PreparedBalanceSheetRead<'_, '_, '_>,
    partition: &Partition,
    issues: &[JournalIssue],
    warnings: &[super::BalanceSheetWarning],
    issue_evidence_complete: bool,
) -> Result<JournalCoverage, BalanceSheetReadError> {
    if !issue_evidence_complete || !issues.is_empty() || !warnings.is_empty() {
        return Ok(JournalCoverage::Partial);
    }
    let mut has_complete = false;
    let mut has_unknown = false;
    let connections: BTreeSet<ConnectionId> = partition
        .movements
        .iter()
        .map(|movement| movement.key.connection_id())
        .collect();
    for conn_id in connections {
        match crate::projection::process::connection_coverage(prepared.read, conn_id)? {
            JournalSourceCoverage::Complete => has_complete = true,
            JournalSourceCoverage::Unknown => has_unknown = true,
            JournalSourceCoverage::Partial => return Ok(JournalCoverage::Partial),
            JournalSourceCoverage::None => {}
        }
    }
    if has_unknown {
        return Ok(JournalCoverage::Unknown);
    }
    if has_complete {
        return Ok(JournalCoverage::Complete);
    }
    Ok(match prepared.generation.coverage {
        ArtifactCoverage::Complete => JournalCoverage::Complete,
        ArtifactCoverage::Partial => JournalCoverage::Partial,
        ArtifactCoverage::Unknown => JournalCoverage::Unknown,
    })
}

fn resolve_connection_network(
    read: &EngineRead<'_>,
    id: ConnectionId,
) -> Result<Option<String>, BalanceSheetReadError> {
    let Some(descriptor) = read.connection_descriptor(id)? else {
        return Ok(None);
    };
    let settings = descriptor
        .configuration
        .as_ref()
        .and_then(|record| record.configuration.settings.as_ref());
    Ok(match settings {
        Some(ConnectionSettings::CoreLn(v)) => Some(v.network.to_string()),
        Some(ConnectionSettings::Lnd(v)) => Some(v.network.to_string()),
        Some(ConnectionSettings::Phoenixd(v)) => Some(v.network.to_string()),
        Some(ConnectionSettings::BitcoinAddress(v)) => Some(v.network.to_string()),
        Some(ConnectionSettings::BitcoinXpub(v)) => Some(v.network.to_string()),
        Some(ConnectionSettings::BitcoinDescriptor(v)) => Some(v.network.to_string()),
        Some(ConnectionSettings::Nwc(_)) => read
            .engine()
            .store
            .nwc_network(id)?
            .map(bitcoin_network_name),
        Some(ConnectionSettings::LiquidDescriptor(_)) => read
            .liquid_genesis(id)?
            .map(|g| clams_storage_sqlite::api::catalogue::liquid_network_name(&g.to_string())),
        Some(ConnectionSettings::Custom(_)) => read.statement_network(id)?.map(|n| n.to_string()),
        Some(ConnectionSettings::Plugin(_) | _) | None => None,
    })
}

fn bitcoin_network_name(network: clams_source::BitcoinNetwork) -> String {
    match network {
        clams_source::BitcoinNetwork::Bitcoin => bitcoin::Network::Bitcoin.to_string(),
        clams_source::BitcoinNetwork::Testnet => bitcoin::Network::Testnet.to_string(),
        clams_source::BitcoinNetwork::Testnet4 => bitcoin::Network::Testnet4.to_string(),
        clams_source::BitcoinNetwork::Signet => bitcoin::Network::Signet.to_string(),
        clams_source::BitcoinNetwork::Regtest => bitcoin::Network::Regtest.to_string(),
    }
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

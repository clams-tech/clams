#![doc = "Loads the journal evidence and coverage a balance sheet read depends on."]

use std::collections::{BTreeMap, BTreeSet};

use clams_journal::artifact::ArtifactCoverage;
use clams_ledger::{ConnectionId, balances::JournalCoverage};
use clams_storage_sqlite::api::{
    JournalIssue, PageLimit, PublishedGeneration, catalogue::ConnectionSettings,
};

use crate::{
    CancellationToken, EngineJournalRead, EngineRead, JournalReadError, JournalSourceCoverage,
    ProjectionError,
};

pub(crate) struct Evidence {
    pub issues: Vec<JournalIssue>,
    pub complete: bool,
}

pub(crate) fn load(
    read: &EngineRead<'_>,
    generation: &PublishedGeneration,
    cancellation: &CancellationToken,
) -> Result<Evidence, JournalReadError> {
    let mut issues = Vec::new();
    let mut cursor = None;
    loop {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None }.into());
        }
        let page = read.journal_issues(cursor.as_ref(), PageLimit::default())?;
        issues.extend(page.items);
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    let complete = count(issues.len())? == generation.issue_count;
    Ok(Evidence { issues, complete })
}

fn count(len: usize) -> Result<u64, JournalReadError> {
    u64::try_from(len)
        .map_err(ProjectionError::invalid_because(
            "balance sheet evidence count exceeds u64",
        ))
        .map_err(JournalReadError::from)
}

pub(crate) fn build_connection_networks(
    read: &EngineRead<'_>,
    reader: &EngineJournalRead<'_>,
    issues: &[JournalIssue],
) -> Result<BTreeMap<ConnectionId, String>, JournalReadError> {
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
    for issue in issues {
        if let Some(conn_id) = issue.connection_id
            && !networks.contains_key(&conn_id)
            && let Some(network) = resolve_connection_network(read, conn_id)?
        {
            networks.insert(conn_id, network);
        }
    }
    Ok(networks)
}

pub(crate) fn issues_for_network(
    all_issues: &[JournalIssue],
    networks: &BTreeMap<ConnectionId, String>,
    target_network: &str,
) -> Vec<JournalIssue> {
    filter_issues(all_issues, networks, |network| network == target_network)
}

pub(crate) fn issues_for_networks(
    all_issues: &[JournalIssue],
    networks: &BTreeMap<ConnectionId, String>,
    included: &BTreeSet<String>,
) -> Vec<JournalIssue> {
    filter_issues(all_issues, networks, |network| included.contains(network))
}

fn filter_issues(
    all_issues: &[JournalIssue],
    networks: &BTreeMap<ConnectionId, String>,
    matches: impl Fn(&str) -> bool,
) -> Vec<JournalIssue> {
    all_issues
        .iter()
        .filter(
            |issue| match issue.connection_id.and_then(|id| networks.get(&id)) {
                Some(network) => matches(network),
                None => true,
            },
        )
        .cloned()
        .collect()
}

pub(crate) fn network_coverage(
    read: &EngineRead<'_>,
    generation: &PublishedGeneration,
    connections: &BTreeSet<ConnectionId>,
    network_issues: &[JournalIssue],
    has_warnings: bool,
    issue_evidence_complete: bool,
) -> Result<JournalCoverage, JournalReadError> {
    if !issue_evidence_complete || !network_issues.is_empty() || has_warnings {
        return Ok(JournalCoverage::Partial);
    }
    let mut has_complete = false;
    let mut has_unknown = false;
    for conn_id in connections {
        match crate::projection::process::connection_coverage(read, *conn_id)? {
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
    Ok(match generation.coverage {
        ArtifactCoverage::Complete => JournalCoverage::Complete,
        ArtifactCoverage::Partial => JournalCoverage::Partial,
        ArtifactCoverage::Unknown => JournalCoverage::Unknown,
    })
}

fn resolve_connection_network(
    read: &EngineRead<'_>,
    id: ConnectionId,
) -> Result<Option<String>, JournalReadError> {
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

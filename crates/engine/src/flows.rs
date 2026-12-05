#![doc = "Durable directed fund-flow reads over one accepted journal generation and live metadata view."]

use std::collections::BTreeMap;

use clams_chart::ChartOfAccounts;
use clams_ledger::{AssetId, ConnectionId, Revision, Timestamp, balances::JournalCoverage};
use clams_reports::flows::{
    ClearingGroup, ClearingLeg, DirectTransferPosting, FlowError, FlowMovement, FlowsReport,
    build_flows_report,
};
use clams_storage_sqlite::api::journal::{
    JournalReadLimits, JournalReportMetadata, JournalWindow, StoredClearingGroup,
};
use clams_storage_sqlite::api::{JournalIssue, PublishedGeneration, StorageError};
use thiserror::Error;

use crate::balance_sheet::evidence;
use crate::{CancellationToken, EngineJournalRead, EngineRead, JournalReadError, ProjectionError};

#[doc = "Inclusive UTC window and optional filters for one fund-flows report."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub struct FlowsRequest {
    #[doc = "Optional inclusive UTC lower bound; omitted includes all history through `to`."]
    pub from: Option<Timestamp>,
    #[doc = "Inclusive UTC upper bound."]
    pub to: Timestamp,
    #[doc = "Optional connection filter (keeps external flows on this connection and internal transfers touching it)."]
    pub connection: Option<ConnectionId>,
    #[doc = "Optional asset filter."]
    pub asset: Option<AssetId>,
    #[doc = "Bounded journal read limits."]
    pub read_limits: JournalReadLimits,
}

impl FlowsRequest {
    #[doc = "Creates a flows request through `to` with default filters and read limits."]
    #[must_use]
    pub fn new(to: Timestamp) -> Self {
        Self {
            from: None,
            to,
            connection: None,
            asset: None,
            read_limits: JournalReadLimits::default(),
        }
    }

    #[doc = "Restricts flows to journals at or after `from` (inclusive)."]
    #[must_use]
    pub const fn with_from(mut self, from: Option<Timestamp>) -> Self {
        self.from = from;
        self
    }

    #[doc = "Restricts flows to one connection."]
    #[must_use]
    pub const fn with_connection(mut self, connection: Option<ConnectionId>) -> Self {
        self.connection = connection;
        self
    }

    #[doc = "Restricts flows to one asset."]
    #[must_use]
    pub const fn with_asset(mut self, asset: Option<AssetId>) -> Self {
        self.asset = asset;
        self
    }

    #[doc = "Overrides the journal read bounds."]
    #[must_use]
    pub const fn with_read_limits(mut self, read_limits: JournalReadLimits) -> Self {
        self.read_limits = read_limits;
        self
    }
}

#[doc = "One source network's directed fund flows."]
#[non_exhaustive]
#[derive(Debug)]
pub struct NetworkFlows {
    #[doc = "Source network label, or unscoped when none was retained."]
    pub network: String,
    #[doc = "Effective source coverage for this generation."]
    pub coverage: JournalCoverage,
    #[doc = "Directed external inflows, pairwise internal transfers, external outflows and unmatched clearing."]
    pub report: FlowsReport,
}

#[doc = "Completed directed fund-flows receipt from one accepted generation and metadata view."]
#[non_exhaustive]
#[derive(Debug)]
pub struct FlowsReceipt {
    #[doc = "Per-network flow projections."]
    pub networks: Vec<NetworkFlows>,
    #[doc = "Accepted journal generation used."]
    pub generation: PublishedGeneration,
    #[doc = "Root revision binding live exclusions, account overrides and transfer links."]
    pub root_revision: Revision,
    #[doc = "Whole journals scanned in the window, including excluded journals."]
    pub scanned_journals: usize,
    #[doc = "Excluded journals in the window."]
    pub excluded_journals: usize,
    #[doc = "Retained build issues copied from the same snapshot."]
    pub issues: Vec<JournalIssue>,
    #[doc = "Whether all declared issues are present in `issues`."]
    pub issue_evidence_complete: bool,
}

#[doc = "Failure while building a fund-flows report."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum FlowsReadError {
    #[doc = "Cancellation requested between bounded units of work."]
    #[error("flows calculation cancelled")]
    Cancelled,
    #[doc = "Publication is absent, stale or inconsistent."]
    #[error(transparent)]
    Projection(#[from] ProjectionError),
    #[doc = "Journal read failed."]
    #[error(transparent)]
    Read(#[from] JournalReadError),
    #[doc = "Storage read or validation failed."]
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[doc = "Pure flow projection failed."]
    #[error(transparent)]
    Flow(#[from] FlowError),
}

#[doc = "Prepared flows read bound to one accepted generation and request."]
pub struct PreparedFlowsRead<'read, 'engine> {
    read: &'read EngineRead<'engine>,
    generation: PublishedGeneration,
    request: FlowsRequest,
}

impl<'engine> EngineRead<'engine> {
    #[doc = "Selects the active journal generation once for metadata and flow calculation."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns cancellation, publication selection, or storage errors."]
    pub fn prepare_flows<'read>(
        &'read self,
        request: &FlowsRequest,
        cancellation: &CancellationToken,
    ) -> Result<PreparedFlowsRead<'read, 'engine>, FlowsReadError> {
        check_cancelled(cancellation)?;
        if let Some(from) = request.from
            && from > request.to
        {
            return Err(StorageError::InvalidInput(
                "flows --from must not be after --to".to_owned(),
            )
            .into());
        }
        let generation =
            crate::Engine::select_active_generation_from_read(self.view(), cancellation)?;
        Ok(PreparedFlowsRead {
            read: self,
            generation,
            request: *request,
        })
    }
}

impl PreparedFlowsRead<'_, '_> {
    #[doc = "Loads the selected generation's complete catalogue snapshot."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns metadata or storage decoding errors."]
    pub fn generation_report_metadata(&self) -> Result<JournalReportMetadata, FlowsReadError> {
        let reader = EngineJournalRead::open(self.read, self.request.read_limits)?;
        Ok(reader.generation_report_metadata()?)
    }

    #[doc = "Calculates per-network directed fund flows for the prepared request."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns cancellation, read, storage, or exact decimal overflow errors."]
    pub fn calculate(
        &self,
        chart: &ChartOfAccounts,
        cancellation: &CancellationToken,
    ) -> Result<FlowsReceipt, FlowsReadError> {
        check_cancelled(cancellation)?;
        let loaded_evidence = evidence::load(self.read, &self.generation, cancellation)?;
        let reader = EngineJournalRead::open(self.read, self.request.read_limits)?;
        let window = JournalWindow {
            time_from: self.request.from,
            time_to: self.request.to,
        };
        let counts = reader.window_counts(&window)?;
        let scanned = usize::try_from(counts.journals).map_err(
            ProjectionError::invalid_because("journal count exceeds platform capacity"),
        )?;
        let excluded = usize::try_from(counts.excluded).map_err(
            ProjectionError::invalid_because("excluded count exceeds platform capacity"),
        )?;
        let movements = reader.window_movements(&window)?;
        check_cancelled(cancellation)?;
        let owned_assets = chart.owned_asset_accounts();
        let transfer_inputs = reader.flow_transfer_inputs(&window, &owned_assets)?;
        check_cancelled(cancellation)?;
        let connection_networks = connection_network_map(&reader)?;
        let partitions = partition_inputs(
            &connection_networks,
            &movements,
            &transfer_inputs,
            self.request.asset,
        );
        let mut networks = Vec::with_capacity(partitions.len());
        for (network, part) in partitions {
            check_cancelled(cancellation)?;
            let mut report = build_flows_report(
                chart,
                &part.movements,
                &part.clearing_legs,
                &part.direct_postings,
            )?;
            if let Some(conn) = self.request.connection {
                filter_report_by_connection(&mut report, conn);
            }
            networks.push(NetworkFlows {
                network,
                coverage: loaded_evidence.coverage,
                report,
            });
        }
        Ok(FlowsReceipt {
            networks,
            generation: self.generation.clone(),
            root_revision: self.read.root_info()?.data_revision,
            scanned_journals: scanned,
            excluded_journals: excluded,
            issues: loaded_evidence.issues,
            issue_evidence_complete: loaded_evidence.complete,
        })
    }
}

#[derive(Default)]
struct NetworkPartition {
    movements: Vec<FlowMovement>,
    clearing_legs: Vec<ClearingLeg>,
    direct_postings: Vec<DirectTransferPosting>,
}

fn connection_network_map(
    reader: &EngineJournalRead<'_>,
) -> Result<BTreeMap<ConnectionId, String>, FlowsReadError> {
    let connections = reader.generation_connection_metadata()?;
    Ok(connections
        .into_iter()
        .map(|conn| {
            (
                conn.id,
                conn.network
                    .unwrap_or_else(|| clams_reports::UNSCOPED_NETWORK.to_owned()),
            )
        })
        .collect())
}

fn partition_inputs(
    networks: &BTreeMap<ConnectionId, String>,
    movements: &[clams_storage_sqlite::api::journal::JournalMovement],
    inputs: &clams_storage_sqlite::api::journal::FlowTransferInputs,
    asset_filter: Option<AssetId>,
) -> BTreeMap<String, NetworkPartition> {
    let mut parts = BTreeMap::<String, NetworkPartition>::new();
    for item in movements {
        if asset_filter.is_some_and(|wanted| wanted != item.asset_id) {
            continue;
        }
        let conn = item.instrument.connection_id();
        let net = network_for(networks, conn);
        parts.entry(net).or_default().movements.push(FlowMovement {
            account_id: item.account_id,
            connection_id: conn,
            asset_id: item.asset_id,
            side: item.side,
            amount: item.amount,
        });
    }
    for leg in &inputs.clearing_legs {
        if asset_filter.is_some_and(|wanted| wanted != leg.asset_id) {
            continue;
        }
        let net = network_for(networks, leg.connection_id);
        parts
            .entry(net)
            .or_default()
            .clearing_legs
            .push(ClearingLeg {
                group: map_clearing_group(&leg.group),
                connection_id: leg.connection_id,
                asset_id: leg.asset_id,
                side: leg.side,
                amount: leg.amount,
            });
    }
    for posting in &inputs.direct_postings {
        if asset_filter.is_some_and(|wanted| wanted != posting.asset_id) {
            continue;
        }
        let net = network_for(networks, posting.connection_id);
        parts
            .entry(net)
            .or_default()
            .direct_postings
            .push(DirectTransferPosting {
                journal_key: posting.journal_key,
                connection_id: posting.connection_id,
                asset_id: posting.asset_id,
                side: posting.side,
                amount: posting.amount,
            });
    }
    if parts.is_empty() {
        parts.insert(
            clams_reports::UNSCOPED_NETWORK.to_owned(),
            NetworkPartition::default(),
        );
    }
    parts
}

fn network_for(networks: &BTreeMap<ConnectionId, String>, conn: ConnectionId) -> String {
    networks
        .get(&conn)
        .cloned()
        .unwrap_or_else(|| clams_reports::UNSCOPED_NETWORK.to_owned())
}

fn map_clearing_group(group: &StoredClearingGroup) -> ClearingGroup {
    match group {
        StoredClearingGroup::Lightning(bytes) => ClearingGroup::Lightning(bytes.clone()),
        StoredClearingGroup::Linked(bytes) => ClearingGroup::Linked(bytes.clone()),
        StoredClearingGroup::UserLink(id) => ClearingGroup::UserLink(*id),
    }
}

fn filter_report_by_connection(report: &mut FlowsReport, conn: ConnectionId) {
    report
        .external_inflows
        .retain(|row| row.connection_id == conn);
    report
        .external_outflows
        .retain(|row| row.connection_id == conn);
    report
        .internal_transfers
        .retain(|row| row.from_connection_id == conn || row.to_connection_id == conn);
    report
        .unmatched_clearing
        .retain(|row| row.connection_id == conn);
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), FlowsReadError> {
    if cancellation.is_cancelled() {
        Err(FlowsReadError::Cancelled)
    } else {
        Ok(())
    }
}

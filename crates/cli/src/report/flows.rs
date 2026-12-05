#![doc = "Runs directed fund-flows reports over one accepted journal generation and live metadata view."]

mod document;

use std::collections::BTreeMap;

use clams_chart::ChartOfAccounts;
use clams_engine::api::journal::{JournalReadLimits, JournalReportMetadata};
use clams_engine::flows::{FlowsReceipt, FlowsRequest, NetworkFlows};
use clams_engine::{CancellationToken, EngineRead};
use clams_ledger::{
    AccountId, Amount, AssetId, ConnectionId, Timestamp, balances::JournalCoverage,
};
use clams_reports::AssetMetadata;
use clams_reports::flows::{ExternalFlow, InternalTransferFlow, UnmatchedClearingFlow};
use serde_json::{Value, json};

use super::{catalogue, issues_json, journal_coverage, lots::report_networks};
use crate::args::report::FlowsArgs;
use crate::chart::persisted_chart_with_history;
use crate::storage::CliResult;

pub(super) struct FlowLabels {
    accounts: BTreeMap<AccountId, (String, String)>,
    assets: BTreeMap<AssetId, AssetMetadata>,
    connections: BTreeMap<ConnectionId, String>,
}

impl FlowLabels {
    fn from_metadata(
        chart: &ChartOfAccounts,
        metadata: &JournalReportMetadata,
        assets: &[AssetMetadata],
    ) -> Self {
        let accounts = chart
            .accounts()
            .map(|account| {
                (
                    account.id(),
                    (
                        account.key().as_str().to_owned(),
                        account.label().as_str().to_owned(),
                    ),
                )
            })
            .collect();
        let asset_map = assets
            .iter()
            .cloned()
            .map(|asset| (asset.id(), asset))
            .collect();
        let connections = metadata
            .connections
            .iter()
            .map(|conn| (conn.id, conn.label.clone()))
            .collect();
        Self {
            accounts,
            assets: asset_map,
            connections,
        }
    }

    pub(super) fn account_label(&self, id: AccountId) -> String {
        self.accounts
            .get(&id)
            .map_or_else(|| id.to_string(), |(_, label)| label.clone())
    }

    fn account_key(&self, id: AccountId) -> Option<&str> {
        self.accounts.get(&id).map(|(key, _)| key.as_str())
    }

    pub(super) fn connection_label(&self, id: ConnectionId) -> String {
        self.connections
            .get(&id)
            .cloned()
            .unwrap_or_else(|| id.to_string())
    }

    pub(super) fn asset(&self, id: AssetId) -> Option<&AssetMetadata> {
        self.assets.get(&id)
    }
}

pub(super) fn run(
    args: &FlowsArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let from = crate::time_input::parse_optional("--from", args.from.as_deref(), None)?;
    let to = crate::time_input::parse_optional("--to", args.to.as_deref(), None)?
        .unwrap_or_else(crate::display::now_timestamp);
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let connection = args
        .connection
        .as_deref()
        .map(|selector| crate::connection::selector::resolve_connection(&engine, selector))
        .transpose()?;
    let asset = args
        .asset
        .as_deref()
        .map(|selector| crate::asset::lookup(&read, selector).map(|record| record.definition.id))
        .transpose()?;
    let request = FlowsRequest::new(to)
        .with_from(from)
        .with_connection(connection)
        .with_asset(asset)
        .with_read_limits(JournalReadLimits::default());
    let prepared = read.prepare_flows(&request, cancellation)?;
    let generation_metadata = prepared.generation_report_metadata()?;
    let chart = persisted_chart_with_history(&read, &generation_metadata.account_definitions)?;
    let assets = catalogue::assets(&generation_metadata)?;
    let labels = FlowLabels::from_metadata(&chart, &generation_metadata, &assets);
    let mut receipt = prepared.calculate(&chart, cancellation)?;
    if let Some(selected) = args.network.as_deref() {
        let allowed = report_networks(&read, Some(selected))?;
        receipt
            .networks
            .retain(|network| allowed.iter().any(|name| name == &network.network));
    }
    if json_output {
        Ok(crate::presentation::format_json(&json_receipt(
            &read, &receipt, &labels, from, to,
        )?)?)
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(&json_receipt(
            &read, &receipt, &labels, from, to,
        )?))
    } else {
        super::document::text(
            document::TITLE,
            document::sections(&receipt, &labels, from, to, args.btc_unit)?,
        )
    }
}

fn json_receipt(
    read: &EngineRead<'_>,
    receipt: &FlowsReceipt,
    labels: &FlowLabels,
    from: Option<Timestamp>,
    to: Timestamp,
) -> CliResult<Value> {
    let next_command = if !receipt.issues.is_empty() {
        Some("clams journals issues list")
    } else if receipt
        .networks
        .iter()
        .any(|network| network.coverage == JournalCoverage::Partial)
    {
        Some("clams connection sync")
    } else {
        None
    };
    Ok(json!({
        "schema": "clams.flows.v1",
        "range": {
            "from": from.map(Timestamp::to_rfc3339),
            "to": to.to_rfc3339(),
            "endpoints_inclusive": true,
        },
        "networks": receipt
            .networks
            .iter()
            .map(|network| network_json(network, labels))
            .collect::<Vec<_>>(),
        "provenance": {
            "generation": receipt.generation.generation,
            "root_revision": receipt.root_revision,
            "scanned_journals": receipt.scanned_journals,
            "excluded_journals": receipt.excluded_journals,
            "issue_evidence_complete": receipt.issue_evidence_complete,
        },
        "issues": issues_json(read, &receipt.issues)?,
        "next_command": next_command,
    }))
}

fn network_json(network: &NetworkFlows, labels: &FlowLabels) -> Value {
    json!({
        "network": network.network,
        "coverage": journal_coverage(network.coverage),
        "external_inflows": network
            .report
            .external_inflows
            .iter()
            .map(|row| external_json(row, labels))
            .collect::<Vec<_>>(),
        "internal_transfers": network
            .report
            .internal_transfers
            .iter()
            .map(|row| internal_json(row, labels))
            .collect::<Vec<_>>(),
        "external_outflows": network
            .report
            .external_outflows
            .iter()
            .map(|row| external_json(row, labels))
            .collect::<Vec<_>>(),
        "unmatched_clearing": network
            .report
            .unmatched_clearing
            .iter()
            .map(|row| unmatched_json(row, labels))
            .collect::<Vec<_>>(),
    })
}

fn external_json(row: &ExternalFlow, labels: &FlowLabels) -> Value {
    let asset = labels.asset(row.asset_id);
    json!({
        "account_id": row.account_id.to_string(),
        "account_key": labels.account_key(row.account_id),
        "account_label": labels.account_label(row.account_id),
        "connection_id": row.connection_id.to_string(),
        "connection_label": labels.connection_label(row.connection_id),
        "asset_id": row.asset_id.to_string(),
        "asset_code": asset.map(AssetMetadata::code),
        "unit": asset.map(AssetMetadata::unit),
        "amount": amount_json(row.amount),
    })
}

fn internal_json(row: &InternalTransferFlow, labels: &FlowLabels) -> Value {
    let asset = labels.asset(row.asset_id);
    json!({
        "from_connection_id": row.from_connection_id.to_string(),
        "from_connection_label": labels.connection_label(row.from_connection_id),
        "to_connection_id": row.to_connection_id.to_string(),
        "to_connection_label": labels.connection_label(row.to_connection_id),
        "asset_id": row.asset_id.to_string(),
        "asset_code": asset.map(AssetMetadata::code),
        "unit": asset.map(AssetMetadata::unit),
        "mechanism": row.mechanism.as_str(),
        "count": row.count,
        "amount": amount_json(row.amount),
    })
}

fn unmatched_json(row: &UnmatchedClearingFlow, labels: &FlowLabels) -> Value {
    let asset = labels.asset(row.asset_id);
    json!({
        "connection_id": row.connection_id.to_string(),
        "connection_label": labels.connection_label(row.connection_id),
        "asset_id": row.asset_id.to_string(),
        "asset_code": asset.map(AssetMetadata::code),
        "unit": asset.map(AssetMetadata::unit),
        "side": row.side.as_str(),
        "mechanism": row.mechanism.as_str(),
        "count": row.count,
        "amount": amount_json(row.amount),
    })
}

fn amount_json(amount: Amount) -> Value {
    json!({
        "value": amount.to_string(),
        "precision": amount.precision(),
    })
}

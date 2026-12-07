#![doc = "Runs directed fund-flows reports over one accepted journal generation and live metadata view."]

mod document;
mod periods;

use std::collections::BTreeMap;

use clams_chart::ChartOfAccounts;
use clams_engine::api::journal::{JournalReadLimits, JournalReportMetadata};
use clams_engine::flows::{FlowsReceipt, FlowsRequest};
use clams_engine::{CancellationToken, EngineRead};
use clams_ledger::{AccountId, AssetId, ConnectionId, Timestamp, Zone, balances::JournalCoverage};
use clams_rates::FiatCode;
use clams_reports::AssetMetadata;
use serde_json::{Map, Value, json};

use super::fiat::FiatPricer;
use super::{catalogue, history, issues_json, lots::report_networks};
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

    pub(super) fn account_key(&self, id: AccountId) -> Option<&str> {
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
    let timezone = history::timezone(&args.tz)?;
    let from = crate::time_input::parse_optional("--from", args.from.as_deref(), Some(timezone))?;
    let to = crate::time_input::parse_optional("--to", args.to.as_deref(), Some(timezone))?
        .unwrap_or_else(crate::display::now_timestamp);
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let fiats = super::fiat::parse_or_configured(&read, &args.fiat)?;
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
    let allowed = args
        .network
        .as_deref()
        .map(|selected| report_networks(&read, Some(selected)))
        .transpose()?;
    if let Some(allowed) = allowed.as_deref() {
        receipt
            .networks
            .retain(|network| allowed.iter().any(|name| name == &network.network));
    }
    let period_flows = match args.interval {
        Some(interval) => periods::calculate(
            &read,
            &chart,
            &periods::PeriodRequest {
                from,
                to,
                interval,
                timezone,
                connection,
                asset,
                allowed_networks: allowed.as_deref(),
            },
            cancellation,
        )?,
        None => Vec::new(),
    };
    let interval_name = args.interval.map(|i| {
        let cal: clams_reports::balance_history::CalendarInterval = i.into();
        cal.as_str()
    });
    let render_ctx = FlowsRenderCtx {
        read: &read,
        receipt: &receipt,
        periods: &period_flows,
        labels: &labels,
        fiats: &fiats,
        from,
        to,
        interval: interval_name,
        timezone,
        consolidate: args.consolidate,
    };
    if json_output {
        Ok(crate::presentation::format_json(&json_receipt(
            &render_ctx,
        )?)?)
    } else if crate::presentation::plain() {
        Ok(crate::presentation::plain_record(&json_receipt(
            &render_ctx,
        )?))
    } else {
        super::document::text(
            document::TITLE,
            document::sections(&document::FlowsDocumentInput {
                read: &read,
                receipt: &receipt,
                periods: &period_flows,
                labels: &labels,
                fiats: &fiats,
                from,
                to,
                timezone,
                btc_unit: args.btc_unit,
            })?,
        )
    }
}

struct FlowsRenderCtx<'a> {
    read: &'a EngineRead<'a>,
    receipt: &'a FlowsReceipt,
    periods: &'a [periods::PeriodFlows],
    labels: &'a FlowLabels,
    fiats: &'a [FiatCode],
    from: Option<Timestamp>,
    to: Timestamp,
    interval: Option<&'static str>,
    timezone: Zone,
    consolidate: bool,
}

fn json_receipt(ctx: &FlowsRenderCtx<'_>) -> CliResult<Value> {
    let next_command = if !ctx.receipt.issues.is_empty() {
        Some("clams journals issues list")
    } else if ctx
        .receipt
        .networks
        .iter()
        .any(|network| network.coverage == JournalCoverage::Partial)
    {
        Some("clams connection sync")
    } else {
        None
    };
    let mut pricer = FiatPricer::default();
    let mut row_ctx = periods::FiatRowCtx {
        read: ctx.read,
        pricer: &mut pricer,
        fiats: ctx.fiats,
        at: ctx.to,
        labels: ctx.labels,
    };
    let mut networks = Vec::with_capacity(ctx.receipt.networks.len());
    for network in &ctx.receipt.networks {
        row_ctx.at = ctx.to;
        let mut net_val = periods::network_json(network, &mut row_ctx)?;
        if ctx.interval.is_some()
            && let Some(obj) = net_val.as_object_mut()
        {
            let mut net_periods = Vec::with_capacity(ctx.periods.len());
            for period in ctx.periods {
                row_ctx.at = period.to;
                if let Some(pnet) = period
                    .receipt
                    .networks
                    .iter()
                    .find(|n| n.network == network.network)
                {
                    let mut pval = periods::network_json(pnet, &mut row_ctx)?;
                    if let Some(pobj) = pval.as_object_mut() {
                        pobj.remove("network");
                        pobj.insert("from".to_owned(), json!(period.from.to_rfc3339()));
                        pobj.insert("to".to_owned(), json!(period.to.to_rfc3339()));
                    }
                    net_periods.push(pval);
                } else {
                    net_periods.push(json!({
                        "from": period.from.to_rfc3339(),
                        "to": period.to.to_rfc3339(),
                        "external_inflows": [],
                        "internal_transfers": [],
                        "external_outflows": [],
                        "unmatched_clearing": [],
                    }));
                }
            }
            obj.insert("periods".to_owned(), Value::Array(net_periods));
        }
        networks.push(net_val);
    }
    let consolidated = ctx
        .consolidate
        .then(|| super::consolidate::summarize_network_entries(&networks));
    let mut map = Map::from_iter([
        ("schema".to_owned(), json!("clams.flows.v1")),
        (
            "range".to_owned(),
            json!({
                "from": ctx.from.map(Timestamp::to_rfc3339),
                "to": ctx.to.to_rfc3339(),
                "endpoints_inclusive": true,
            }),
        ),
        ("networks".to_owned(), Value::Array(networks)),
        (
            "provenance".to_owned(),
            json!({
                "generation": ctx.receipt.generation.generation,
                "root_revision": ctx.receipt.root_revision,
                "scanned_journals": ctx.receipt.scanned_journals,
                "excluded_journals": ctx.receipt.excluded_journals,
                "issue_evidence_complete": ctx.receipt.issue_evidence_complete,
            }),
        ),
        (
            "issues".to_owned(),
            Value::Array(issues_json(ctx.read, &ctx.receipt.issues)?),
        ),
        ("next_command".to_owned(), json!(next_command)),
    ]);
    if let Some(interval) = ctx.interval {
        map.insert("interval".to_owned(), json!(interval));
        map.insert("timezone".to_owned(), json!(ctx.timezone.to_string()));
    }
    if let Some(tiers) = consolidated {
        map.insert("consolidated".to_owned(), Value::Array(tiers));
    }
    Ok(Value::Object(map))
}

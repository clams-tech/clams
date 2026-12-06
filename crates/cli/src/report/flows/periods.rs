#![doc = "Periodic bucket calculation and optional fiat valuation helpers for directed fund flows."]

use clams_chart::ChartOfAccounts;
use clams_engine::api::journal::JournalReadLimits;
use clams_engine::flows::{FlowsReceipt, FlowsRequest, NetworkFlows};
use clams_engine::{CancellationToken, EngineRead};
use clams_ledger::{Amount, AssetId, ConnectionId, Timestamp, Zone};
use clams_rates::FiatCode;
use clams_reports::AssetMetadata;
use clams_reports::balance_history::SampleSchedule;
use clams_reports::flows::{ExternalFlow, InternalTransferFlow, UnmatchedClearingFlow};
use serde_json::{Map, Value, json};

use super::FlowLabels;
use crate::args::report::HistoryInterval;
use crate::report::fiat::FiatPricer;
use crate::report::{history, journal_coverage};
use crate::storage::CliResult;

#[doc = "One inclusive calendar bucket `[from, to]` of fund flows."]
pub(super) struct PeriodFlows {
    pub from: Timestamp,
    pub to: Timestamp,
    pub receipt: FlowsReceipt,
}

#[doc = "Inputs needed to partition fund flows into calendar buckets."]
pub(super) struct PeriodRequest<'a> {
    pub from: Option<Timestamp>,
    pub to: Timestamp,
    pub interval: HistoryInterval,
    pub timezone: Zone,
    pub connection: Option<ConnectionId>,
    pub asset: Option<AssetId>,
    pub allowed_networks: Option<&'a [String]>,
}

pub(super) fn calculate(
    read: &EngineRead<'_>,
    chart: &ChartOfAccounts,
    req: &PeriodRequest<'_>,
    cancellation: &CancellationToken,
) -> CliResult<Vec<PeriodFlows>> {
    let start = if let Some(from) = req.from {
        from
    } else {
        let Some(span) = read
            .journals(JournalReadLimits::default())?
            .activity_span()?
        else {
            return Ok(Vec::new());
        };
        span.first
    };
    if start > req.to {
        return Err("--from must not be after --to".into());
    }
    let schedule = SampleSchedule::try_new(
        start,
        req.to,
        &req.timezone,
        req.interval.into(),
        history::MAX_HISTORY_SAMPLES,
    )?;
    let cutoffs = schedule.cutoffs();
    let windows = inclusive_windows(cutoffs, start, req.to)?;
    let mut periods = Vec::with_capacity(windows.len());
    for (bucket_from, bucket_to) in windows {
        let bucket_req = FlowsRequest::new(bucket_to)
            .with_from(Some(bucket_from))
            .with_connection(req.connection)
            .with_asset(req.asset)
            .with_read_limits(JournalReadLimits::default());
        let prepared = read.prepare_flows(&bucket_req, cancellation)?;
        let mut receipt = prepared.calculate(chart, cancellation)?;
        if let Some(allowed) = req.allowed_networks {
            receipt
                .networks
                .retain(|network| allowed.iter().any(|name| name == &network.network));
        }
        periods.push(PeriodFlows {
            from: bucket_from,
            to: bucket_to,
            receipt,
        });
    }
    Ok(periods)
}

fn inclusive_windows(
    cutoffs: &[Timestamp],
    start: Timestamp,
    end: Timestamp,
) -> CliResult<Vec<(Timestamp, Timestamp)>> {
    if cutoffs.len() <= 1 {
        return Ok(vec![(start, end)]);
    }
    let last_idx = cutoffs.len().saturating_sub(2);
    let mut out = Vec::with_capacity(cutoffs.len().saturating_sub(1));
    for (idx, pair) in cutoffs.windows(2).enumerate() {
        if let [first, second] = pair {
            let bucket_to = if idx == last_idx {
                *second
            } else {
                sub_one_nano(*second)?
            };
            out.push((*first, bucket_to));
        }
    }
    Ok(out)
}

fn sub_one_nano(ts: Timestamp) -> CliResult<Timestamp> {
    let nanos = ts.timestamp_subsec_nanos();
    let (secs, prev_nanos) = if nanos > 0 {
        (ts.timestamp(), nanos.saturating_sub(1))
    } else {
        (
            ts.timestamp()
                .checked_sub(1)
                .ok_or("flow bucket timestamp underflow")?,
            999_999_999,
        )
    };
    Timestamp::from_timestamp(secs, prev_nanos)
        .ok_or_else(|| "flow bucket timestamp underflow".into())
}

#[doc = "Shared context for optional fiat valuation of flow rows."]
pub(super) struct FiatRowCtx<'a> {
    pub read: &'a EngineRead<'a>,
    pub pricer: &'a mut FiatPricer,
    pub fiats: &'a [FiatCode],
    pub at: Timestamp,
    pub labels: &'a FlowLabels,
}

#[doc = "Attaches `fiat_valuations` to a JSON object for one flow row amount when `--fiat` is non-empty."]
fn attach_fiat(
    map: &mut Map<String, Value>,
    ctx: &mut FiatRowCtx<'_>,
    asset_id: AssetId,
    amount: Amount,
) -> CliResult<()> {
    if ctx.fiats.is_empty() {
        return Ok(());
    }
    let code = ctx.labels.asset(asset_id).map(AssetMetadata::code);
    let valued =
        ctx.pricer
            .value_items(ctx.read, ctx.fiats, ctx.at, &[(code, amount.value())], None)?;
    map.insert("fiat_valuations".to_owned(), Value::Object(valued));
    Ok(())
}

pub(super) fn network_json(network: &NetworkFlows, ctx: &mut FiatRowCtx<'_>) -> CliResult<Value> {
    let external_inflows = network
        .report
        .external_inflows
        .iter()
        .map(|row| external_json(row, ctx))
        .collect::<CliResult<Vec<_>>>()?;
    let internal_transfers = network
        .report
        .internal_transfers
        .iter()
        .map(|row| internal_json(row, ctx))
        .collect::<CliResult<Vec<_>>>()?;
    let external_outflows = network
        .report
        .external_outflows
        .iter()
        .map(|row| external_json(row, ctx))
        .collect::<CliResult<Vec<_>>>()?;
    let unmatched_clearing = network
        .report
        .unmatched_clearing
        .iter()
        .map(|row| unmatched_json(row, ctx))
        .collect::<CliResult<Vec<_>>>()?;
    Ok(json!({
        "network": network.network,
        "coverage": journal_coverage(network.coverage),
        "external_inflows": external_inflows,
        "internal_transfers": internal_transfers,
        "external_outflows": external_outflows,
        "unmatched_clearing": unmatched_clearing,
    }))
}

fn insert_asset_fields(
    map: &mut Map<String, Value>,
    ctx: &mut FiatRowCtx<'_>,
    asset_id: AssetId,
    amount: Amount,
) -> CliResult<()> {
    let asset = ctx.labels.asset(asset_id);
    map.insert("asset_id".to_owned(), json!(asset_id.to_string()));
    map.insert(
        "asset_code".to_owned(),
        json!(asset.map(AssetMetadata::code)),
    );
    map.insert("unit".to_owned(), json!(asset.map(AssetMetadata::unit)));
    map.insert("amount".to_owned(), amount_json(amount));
    attach_fiat(map, ctx, asset_id, amount)
}

fn external_json(row: &ExternalFlow, ctx: &mut FiatRowCtx<'_>) -> CliResult<Value> {
    let mut map = Map::from_iter([
        ("account_id".to_owned(), json!(row.account_id.to_string())),
        (
            "account_key".to_owned(),
            json!(ctx.labels.account_key(row.account_id)),
        ),
        (
            "account_label".to_owned(),
            json!(ctx.labels.account_label(row.account_id)),
        ),
        (
            "connection_id".to_owned(),
            json!(row.connection_id.to_string()),
        ),
        (
            "connection_label".to_owned(),
            json!(ctx.labels.connection_label(row.connection_id)),
        ),
    ]);
    insert_asset_fields(&mut map, ctx, row.asset_id, row.amount)?;
    Ok(Value::Object(map))
}

fn internal_json(row: &InternalTransferFlow, ctx: &mut FiatRowCtx<'_>) -> CliResult<Value> {
    let mut map = Map::from_iter([
        (
            "from_connection_id".to_owned(),
            json!(row.from_connection_id.to_string()),
        ),
        (
            "from_connection_label".to_owned(),
            json!(ctx.labels.connection_label(row.from_connection_id)),
        ),
        (
            "to_connection_id".to_owned(),
            json!(row.to_connection_id.to_string()),
        ),
        (
            "to_connection_label".to_owned(),
            json!(ctx.labels.connection_label(row.to_connection_id)),
        ),
        ("mechanism".to_owned(), json!(row.mechanism.as_str())),
        ("count".to_owned(), json!(row.count)),
    ]);
    insert_asset_fields(&mut map, ctx, row.asset_id, row.amount)?;
    Ok(Value::Object(map))
}

fn unmatched_json(row: &UnmatchedClearingFlow, ctx: &mut FiatRowCtx<'_>) -> CliResult<Value> {
    let mut map = Map::from_iter([
        (
            "connection_id".to_owned(),
            json!(row.connection_id.to_string()),
        ),
        (
            "connection_label".to_owned(),
            json!(ctx.labels.connection_label(row.connection_id)),
        ),
        ("side".to_owned(), json!(row.side.as_str())),
        ("mechanism".to_owned(), json!(row.mechanism.as_str())),
        ("count".to_owned(), json!(row.count)),
    ]);
    insert_asset_fields(&mut map, ctx, row.asset_id, row.amount)?;
    Ok(Value::Object(map))
}

fn amount_json(amount: Amount) -> Value {
    json!({
        "value": amount.to_string(),
        "precision": amount.precision(),
    })
}

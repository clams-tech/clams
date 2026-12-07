#![doc = "One-call `clams balances` view: per-connection, per-asset wallet balances with fiat valuations and consolidated tier totals."]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use clams_chart::NormalBalance;
use clams_engine::CancellationToken;
use clams_ledger::{ConnectionId, Decimal, Timestamp};
use clams_rates::FiatCode;
use clap::Args;
use serde_json::{Map, Value, json};

use crate::args::report::BtcDisplayUnit;
use crate::report::consolidate::{
    NetworkTier, format_signed_unit, merge_status, signed_decimal_text, tier_of,
};
use crate::report::fiat::{FiatPricer, is_bitcoin_code, signed_net};
use crate::storage::CliResult;
use crate::table;

#[doc = "Arguments for the top-level `clams balances` summary command."]
#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams balances\n  clams balances --fiat USD,EUR --json\n  clams balances --network bitcoin --btc-unit btc\n\nJSON schema: clams.balances.v1 (run `clams balances --help` for details).",
    after_long_help = "Examples:\n  clams balances\n  clams balances --fiat USD,EUR --json\n  clams balances --network bitcoin --btc-unit btc\n\nShows per-connection, per-asset wallet balances with fiat valuations (defaulting to the book's saved reporting currency) and consolidated totals grouped by compatible network tier (mainnet: bitcoin + liquid; testnet; regtest). JSON uses schema clams.balances.v1."
)]
pub(crate) struct BalancesArgs {
    #[doc = "Cutoff timestamp (RFC 3339 or YYYY-MM-DD); defaults to now."]
    #[arg(long, value_name = "TIMESTAMP")]
    pub as_of: Option<String>,
    #[doc = "Comma-separated fiat currency codes (e.g. USD,EUR); defaults to the saved reporting currency."]
    #[arg(long, value_delimiter = ',', value_name = "CODES")]
    pub fiat: Vec<String>,
    #[doc = "Restrict output to one network (e.g. bitcoin, liquid, regtest)."]
    #[arg(long, value_name = "NETWORK")]
    pub network: Option<String>,
    #[doc = "Unit used to format BTC/L-BTC quantities in human output."]
    #[arg(long, value_enum, default_value_t = BtcDisplayUnit::Sat)]
    pub btc_unit: BtcDisplayUnit,
    #[doc = "Allow running on the last published journal generation when stale."]
    #[arg(long)]
    pub allow_stale: bool,
}

struct ConnectionBalanceKey {
    connection_id: ConnectionId,
    label: String,
    network: String,
    tier: NetworkTier,
    deleted: bool,
}

#[derive(Default)]
struct AssetBucket {
    total: Decimal,
    accounts: BTreeMap<String, Decimal>,
}

#[derive(Default)]
struct TierSummary {
    networks: BTreeSet<String>,
    status: &'static str,
    btc_sat: Decimal,
    assets: BTreeMap<(String, String, u8), Decimal>,
}

pub(crate) fn run(
    args: &BalancesArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    crate::presentation::set_allow_stale(args.allow_stale);
    let as_of = crate::time_input::parse_optional("--as-of", args.as_of.as_deref(), None)?
        .unwrap_or_else(crate::display::now_timestamp);
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let stale = args.allow_stale && read.is_active_generation_stale()?;
    let fiats = crate::report::fiat::parse_or_configured(&read, &args.fiat)?;
    let (receipt, _assets) = crate::report::load_balance_sheet_by_connection(
        &read,
        as_of,
        args.network.as_deref(),
        cancellation,
    )?;
    let (connections, tiers) = collect_balances(&receipt)?;
    let mut pricer = FiatPricer::default();
    if json_output {
        let mut doc = render_json(&read, &mut pricer, as_of, &fiats, &connections, &tiers)?;
        if stale && let Some(obj) = doc.as_object_mut() {
            obj.insert("journals_stale".to_owned(), json!(true));
            obj.insert("next_command".to_owned(), json!("clams journals process"));
        }
        return Ok(crate::presentation::format_json(&doc)?);
    }
    if crate::presentation::plain() {
        let mut doc = render_json(&read, &mut pricer, as_of, &fiats, &connections, &tiers)?;
        if stale && let Some(obj) = doc.as_object_mut() {
            obj.insert("journals_stale".to_owned(), json!(true));
        }
        return Ok(crate::presentation::plain_record(&doc));
    }
    let text = render_human(
        &read,
        &mut pricer,
        as_of,
        &fiats,
        &connections,
        &tiers,
        args.btc_unit,
    )?;
    if stale {
        Ok(format!(
            "Warning: active journal generation is stale; run `clams journals process` to refresh.\n\n{text}"
        ))
    } else {
        Ok(text)
    }
}

type ConnectionAssetMap = BTreeMap<(String, String, u8), AssetBucket>;
type CollectedBalances = (
    Vec<(ConnectionBalanceKey, ConnectionAssetMap)>,
    BTreeMap<NetworkTier, TierSummary>,
);

fn collect_balances(
    receipt: &clams_engine::balance_sheet::BalanceSheetReceipt,
) -> CliResult<CollectedBalances> {
    let mut by_conn =
        BTreeMap::<(String, ConnectionId), (ConnectionBalanceKey, ConnectionAssetMap)>::new();
    let mut tiers = BTreeMap::<NetworkTier, TierSummary>::new();
    for net in &receipt.networks {
        let tier = tier_of(&net.network);
        let tier_entry = tiers.entry(tier).or_insert_with(|| TierSummary {
            status: "complete",
            ..TierSummary::default()
        });
        tier_entry.networks.insert(net.network.clone());
        let status = crate::report::balance_status(net.report.account_balances().status());
        tier_entry.status = merge_status(tier_entry.status, status);
        for account in net.report.account_balances().accounts() {
            let key = account.account().key().as_str();
            if !key.starts_with("assets.") || key.starts_with("assets.clearing") {
                continue;
            }
            let account_label = account.account().label().as_str().to_owned();
            for asset_row in account.assets() {
                let asset = asset_row.asset();
                for conn_row in asset_row.connections() {
                    let net_bal = conn_row.quantities().observed_net();
                    let signed = signed_net(net_bal, NormalBalance::Debit)?;
                    let precision = net_bal.amount().precision();
                    let conn = conn_row.connection();
                    let map_key = (net.network.clone(), conn.id());
                    let (_, asset_map) = by_conn.entry(map_key).or_insert_with(|| {
                        (
                            ConnectionBalanceKey {
                                connection_id: conn.id(),
                                label: conn.label().to_owned(),
                                network: net.network.clone(),
                                tier,
                                deleted: conn.is_deleted(),
                            },
                            BTreeMap::new(),
                        )
                    });
                    let asset_key = (asset.code().to_owned(), asset.unit().to_owned(), precision);
                    let bucket = asset_map.entry(asset_key.clone()).or_default();
                    bucket.total = bucket
                        .total
                        .checked_add(signed)
                        .ok_or("connection balance overflow")?;
                    let acct_slot = bucket
                        .accounts
                        .entry(account_label.clone())
                        .or_insert(Decimal::ZERO);
                    *acct_slot = acct_slot
                        .checked_add(signed)
                        .ok_or("connection account balance overflow")?;
                    let tier_asset = tier_entry.assets.entry(asset_key).or_insert(Decimal::ZERO);
                    *tier_asset = tier_asset
                        .checked_add(signed)
                        .ok_or("tier asset balance overflow")?;
                    if is_bitcoin_code(asset.code()) {
                        tier_entry.btc_sat = tier_entry
                            .btc_sat
                            .checked_add(signed)
                            .ok_or("tier BTC balance overflow")?;
                    }
                }
            }
        }
    }
    let mut connections: Vec<_> = by_conn.into_values().collect();
    connections.sort_by(|left, right| {
        left.0
            .tier
            .cmp(&right.0.tier)
            .then_with(|| left.0.label.cmp(&right.0.label))
            .then_with(|| left.0.network.cmp(&right.0.network))
    });
    Ok((connections, tiers))
}

fn render_json(
    read: &clams_engine::EngineRead<'_>,
    pricer: &mut FiatPricer,
    as_of: Timestamp,
    fiats: &[FiatCode],
    connections: &[(ConnectionBalanceKey, ConnectionAssetMap)],
    tiers: &BTreeMap<NetworkTier, TierSummary>,
) -> CliResult<Value> {
    let mut tier_rows = Vec::with_capacity(tiers.len());
    for (tier, summary) in tiers {
        let items: Vec<(Option<&str>, Decimal)> = summary
            .assets
            .iter()
            .map(|((code, _, _), val)| (Some(code.as_str()), *val))
            .collect();
        let assets_json = summary
            .assets
            .iter()
            .map(|((code, unit, precision), val)| {
                Ok(json!({
                    "asset": code,
                    "unit": unit,
                    "value": signed_decimal_text(*val, *precision)?,
                    "precision": precision,
                }))
            })
            .collect::<CliResult<Vec<_>>>()?;
        let mut map = Map::from_iter([
            ("tier".to_owned(), json!(tier.as_str())),
            (
                "networks".to_owned(),
                json!(summary.networks.iter().cloned().collect::<Vec<_>>()),
            ),
            ("status".to_owned(), json!(summary.status)),
            (
                "btc_total".to_owned(),
                json!({
                    "value": signed_decimal_text(summary.btc_sat, 3)?,
                    "unit": "sat",
                    "precision": 3,
                }),
            ),
            ("assets".to_owned(), Value::Array(assets_json)),
        ]);
        if !fiats.is_empty() {
            map.insert(
                "fiat_valuations".to_owned(),
                Value::Object(pricer.value_items(read, fiats, as_of, &items, None)?),
            );
        }
        tier_rows.push(Value::Object(map));
    }
    let mut conn_rows = Vec::with_capacity(connections.len());
    for (info, assets) in connections {
        let mut balances = Vec::with_capacity(assets.len());
        for ((code, unit, precision), bucket) in assets {
            let mut accounts = Map::new();
            for (acct, val) in &bucket.accounts {
                accounts.insert(acct.clone(), json!(signed_decimal_text(*val, *precision)?));
            }
            let mut bal = Map::from_iter([
                ("asset".to_owned(), json!(code)),
                ("unit".to_owned(), json!(unit)),
                (
                    "value".to_owned(),
                    json!(signed_decimal_text(bucket.total, *precision)?),
                ),
                ("precision".to_owned(), json!(precision)),
                ("accounts".to_owned(), Value::Object(accounts)),
            ]);
            if !fiats.is_empty() {
                let items = [(Some(code.as_str()), bucket.total)];
                bal.insert(
                    "fiat_valuations".to_owned(),
                    Value::Object(pricer.value_items(read, fiats, as_of, &items, None)?),
                );
            }
            balances.push(Value::Object(bal));
        }
        conn_rows.push(json!({
            "connection_id": info.connection_id.to_string(),
            "label": info.label,
            "network": info.network,
            "tier": info.tier.as_str(),
            "deleted": info.deleted,
            "balances": balances,
        }));
    }
    let next_command = tier_rows
        .iter()
        .filter_map(|tier| tier.get("fiat_valuations").and_then(Value::as_object))
        .flat_map(Map::values)
        .find_map(|entry| entry.get("next_command").and_then(Value::as_str))
        .map(str::to_owned);
    Ok(json!({
        "schema": "clams.balances.v1",
        "as_of": as_of.to_rfc3339(),
        "tiers": tier_rows,
        "connections": conn_rows,
        "next_command": next_command,
    }))
}

fn render_human(
    read: &clams_engine::EngineRead<'_>,
    pricer: &mut FiatPricer,
    as_of: Timestamp,
    fiats: &[FiatCode],
    connections: &[(ConnectionBalanceKey, ConnectionAssetMap)],
    tiers: &BTreeMap<NetworkTier, TierSummary>,
    btc_unit: BtcDisplayUnit,
) -> CliResult<String> {
    if connections.is_empty() {
        return Ok("No wallet balances recorded.".to_owned());
    }
    let mut headers: Vec<&str> = vec!["Connection", "Network", "Asset", "Balance"];
    for fiat in fiats {
        headers.push(fiat.as_str());
    }
    let mut rows = Vec::new();
    for (info, assets) in connections {
        for ((code, unit, precision), bucket) in assets {
            let mut row = vec![
                info.label.clone(),
                info.network.clone(),
                code.clone(),
                format_signed_unit(bucket.total, unit, *precision, btc_unit)?,
            ];
            for fiat in fiats {
                let cell = pricer
                    .value_asset(read, fiat, as_of, Some(code), bucket.total, None)?
                    .and_then(|v| v.formatted_value().transpose())
                    .transpose()?
                    .unwrap_or_else(|| "-".to_owned());
                row.push(cell);
            }
            rows.push(row);
        }
    }
    let mut out = table::render(&headers, &rows);
    let mut missing_hint: Option<String> = None;
    for (tier, summary) in tiers {
        let nets: Vec<&str> = summary.networks.iter().map(String::as_str).collect();
        let btc_str = format_signed_unit(summary.btc_sat, "sat", 3, btc_unit)?;
        let items: Vec<(Option<&str>, Decimal)> = summary
            .assets
            .iter()
            .map(|((code, _, _), val)| (Some(code.as_str()), *val))
            .collect();
        let fiat_map = pricer.value_items(read, fiats, as_of, &items, None)?;
        if missing_hint.is_none() {
            missing_hint = fiat_map
                .values()
                .find_map(|entry| entry.get("next_command").and_then(Value::as_str))
                .map(str::to_owned);
        }
        let fiat_parts: Vec<String> = fiats
            .iter()
            .filter_map(|fiat| {
                let entry = fiat_map.get(fiat.as_str())?;
                let val = entry.get("value").and_then(Value::as_str)?;
                if let Some(age) = entry.get("age_hours").and_then(Value::as_i64) {
                    Some(format!("{val} {} ({age}h old)", fiat.as_str()))
                } else {
                    Some(format!("{val} {}", fiat.as_str()))
                }
            })
            .collect();
        let fiat_suffix = if fiat_parts.is_empty() {
            String::new()
        } else {
            format!(" ({})", fiat_parts.join(", "))
        };
        write!(
            out,
            "\nTotal [{}] ({}; status {}): {btc_str}{fiat_suffix}",
            tier.as_str(),
            nets.join(" + "),
            summary.status
        )?;
    }
    if let Some(cmd) = missing_hint {
        write!(out, "\nNext: {cmd}")?;
    }
    Ok(out)
}

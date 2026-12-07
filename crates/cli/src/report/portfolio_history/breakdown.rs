#![doc = "Per-cutoff connection or account balance breakdown for portfolio history."]

use std::collections::BTreeMap;

use clams_chart::AccountKind;
use clams_engine::api::journal::JournalReadLimits;
use clams_engine::balance_history::BalanceHistoryRequest;
use clams_engine::{CancellationToken, EngineRead};
use clams_ledger::{Amount, Decimal, Timestamp, Zone};
use clams_rates::FiatCode;
use clams_reports::balance_history::{AccountSelection, BalanceHistoryOptions};
use serde_json::{Map, Value, json};

use crate::args::report::{BalanceBy, HistoryInterval, PortfolioBy};
use crate::report::fiat::{FiatPricer, is_bitcoin_code, signed_net};
use crate::report::{account_options, catalogue};
use crate::storage::CliResult;

#[doc = "One connection or account row inside a portfolio-history sample."]
pub(super) struct BreakdownRow {
    pub id: String,
    pub key: Option<String>,
    pub label: String,
    pub quantity_sats: Decimal,
    pub fiat_valuations: Map<String, Value>,
}

impl BreakdownRow {
    pub(super) fn to_json(&self, by: PortfolioBy) -> CliResult<Value> {
        let abs = Amount::new(self.quantity_sats.abs(), 3)?;
        let value_str = if self.quantity_sats.is_sign_negative() && !self.quantity_sats.is_zero() {
            format!("-{abs}")
        } else {
            abs.to_string()
        };
        let mut map = Map::new();
        match by {
            PortfolioBy::Connection => {
                map.insert("connection_id".to_owned(), json!(self.id));
                map.insert("connection_label".to_owned(), json!(self.label));
            }
            PortfolioBy::Account => {
                map.insert("account_id".to_owned(), json!(self.id));
                map.insert("account_key".to_owned(), json!(self.key));
                map.insert("account_label".to_owned(), json!(self.label));
            }
        }
        map.insert(
            "quantity".to_owned(),
            json!({"value": value_str, "precision": 3}),
        );
        map.insert(
            "fiat_valuations".to_owned(),
            Value::Object(self.fiat_valuations.clone()),
        );
        Ok(Value::Object(map))
    }
}

#[doc = "Per-network, per-cutoff breakdown map for portfolio history."]
pub(super) type BreakdownMap = BTreeMap<(String, Timestamp), Vec<BreakdownRow>>;

pub(super) struct BreakdownRequest<'a> {
    pub read: &'a EngineRead<'a>,
    pub from: Timestamp,
    pub to: Timestamp,
    pub timezone: Zone,
    pub interval: HistoryInterval,
    pub by: PortfolioBy,
    pub fiats: &'a [FiatCode],
    pub allowed_networks: &'a [String],
    pub cancellation: &'a CancellationToken,
}

pub(super) fn compute(req: &BreakdownRequest<'_>) -> CliResult<BreakdownMap> {
    let balance_by = match req.by {
        PortfolioBy::Connection => Some(BalanceBy::Connection),
        PortfolioBy::Account => None,
    };
    let bh_request = BalanceHistoryRequest::new(
        req.from,
        req.to,
        req.timezone,
        req.interval.into(),
        BalanceHistoryOptions::new(AccountSelection::All, account_options(balance_by)),
    )
    .with_read_limits(JournalReadLimits::default());
    let prepared = req
        .read
        .prepare_balance_history(&bh_request, req.cancellation)?;
    let meta = prepared.generation_report_metadata()?;
    let chart = crate::chart::persisted_chart_with_history(req.read, &meta.account_definitions)?;
    let assets = catalogue::assets(&meta)?;
    let bh_meta = catalogue::balance_metadata(&meta, &assets, balance_by)?;
    let receipt = prepared.calculate(&chart, &bh_meta, req.cancellation)?;
    let mut pricer = FiatPricer::default();
    let mut out = BreakdownMap::new();
    for network in &receipt.networks {
        if !req.allowed_networks.iter().any(|n| n == &network.network) {
            continue;
        }
        for sample in &network.samples {
            let rows = match req.by {
                PortfolioBy::Connection => {
                    connection_rows(req.read, &mut pricer, sample, req.fiats)?
                }
                PortfolioBy::Account => account_rows(req.read, &mut pricer, sample, req.fiats)?,
            };
            out.insert((network.network.clone(), sample.as_of()), rows);
        }
    }
    Ok(out)
}

fn connection_rows(
    read: &EngineRead<'_>,
    pricer: &mut FiatPricer,
    sample: &clams_reports::balance_history::BalanceHistorySample,
    fiats: &[FiatCode],
) -> CliResult<Vec<BreakdownRow>> {
    let mut totals = BTreeMap::<String, (String, Decimal)>::new();
    for account_row in sample.accounts() {
        let account = account_row.account();
        if account.kind() != AccountKind::Asset
            || account.key().as_str().starts_with("assets.clearing")
        {
            continue;
        }
        for asset in account_row.assets() {
            if !is_bitcoin_code(asset.asset().code()) {
                continue;
            }
            for conn in asset.connections() {
                let signed =
                    signed_net(conn.quantities().observed_net(), account.normal_balance())?;
                let id = conn.connection().id().to_string();
                let label = conn.connection().label().to_owned();
                let entry = totals.entry(id).or_insert((label, Decimal::ZERO));
                entry.1 = entry
                    .1
                    .checked_add(signed)
                    .ok_or("portfolio connection breakdown overflow")?;
            }
        }
    }
    build_rows(read, pricer, sample.as_of(), fiats, totals)
}

fn account_rows(
    read: &EngineRead<'_>,
    pricer: &mut FiatPricer,
    sample: &clams_reports::balance_history::BalanceHistorySample,
    fiats: &[FiatCode],
) -> CliResult<Vec<BreakdownRow>> {
    let mut out = Vec::new();
    for account_row in sample.accounts() {
        let account = account_row.account();
        if account.kind() != AccountKind::Asset
            || account.key().as_str().starts_with("assets.clearing")
        {
            continue;
        }
        let mut sum = Decimal::ZERO;
        let mut seen = false;
        for asset in account_row.assets() {
            if !is_bitcoin_code(asset.asset().code()) {
                continue;
            }
            let Some(direct) = asset.direct() else {
                continue;
            };
            let signed = signed_net(direct.observed_net(), account.normal_balance())?;
            sum = sum
                .checked_add(signed)
                .ok_or("portfolio account breakdown overflow")?;
            seen = true;
        }
        if !seen || sum.is_zero() {
            continue;
        }
        let fiat_valuations =
            pricer.value_items(read, fiats, sample.as_of(), &[(Some("BTC"), sum)], None)?;
        out.push(BreakdownRow {
            id: account.id().to_string(),
            key: Some(account.key().as_str().to_owned()),
            label: account.label().as_str().to_owned(),
            quantity_sats: sum,
            fiat_valuations,
        });
    }
    Ok(out)
}

fn build_rows(
    read: &EngineRead<'_>,
    pricer: &mut FiatPricer,
    as_of: Timestamp,
    fiats: &[FiatCode],
    totals: BTreeMap<String, (String, Decimal)>,
) -> CliResult<Vec<BreakdownRow>> {
    let mut out = Vec::new();
    for (id, (label, qty)) in totals {
        if qty.is_zero() {
            continue;
        }
        let fiat_valuations =
            pricer.value_items(read, fiats, as_of, &[(Some("BTC"), qty)], None)?;
        out.push(BreakdownRow {
            id,
            key: None,
            label,
            quantity_sats: qty,
            fiat_valuations,
        });
    }
    Ok(out)
}

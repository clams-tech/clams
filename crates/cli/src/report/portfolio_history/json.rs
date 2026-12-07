#![doc = "Paginated JSON presentation of scalar portfolio samples unified under top-level `networks[]` without duplicating `coverage_issues` per fiat."]

use std::collections::{BTreeMap, BTreeSet};

use clams_engine::{PortfolioHistoryReceipt, PortfolioHistoryRequest};
use clams_ledger::ConnectionId;
use clams_reports::portfolio_history::{PortfolioPrice, PortfolioSample};
use serde_json::{Map, Value, json};

use super::CurrencySeries;
use super::breakdown::BreakdownMap;
use super::selection;
use crate::{
    args::report::{PortfolioBy, PortfolioHistoryArgs},
    report::{
        bounded::bounded_render,
        lots::json::{amount_json, input_coverage_name, key_json, origin_json, scope_json},
        pagination::PageWindow,
    },
    storage::CliResult,
};

pub(super) struct RenderRequest<'a> {
    pub series: &'a [CurrencySeries],
    pub request: &'a PortfolioHistoryRequest,
    pub args: &'a PortfolioHistoryArgs,
    pub breakdowns: Option<&'a BreakdownMap>,
    pub labels: &'a BTreeMap<ConnectionId, String>,
    pub window: PageWindow,
    pub next: Option<&'a str>,
}

pub(super) fn render(req: &RenderRequest<'_>) -> CliResult<String> {
    let top_next_command = req
        .series
        .iter()
        .flat_map(|entry| entry.receipts.iter())
        .find_map(selection::rate_hint);
    let networks = render_networks(req.series, req.args, req.breakdowns, req.labels, req.window)?;
    let consolidated = req
        .args
        .consolidate
        .then(|| crate::report::consolidate::summarize_network_entries(&networks));
    let fiats: Vec<&str> = req.series.iter().map(|s| s.fiat.as_str()).collect();
    let mut map = Map::from_iter([
        ("schema".to_owned(), json!("clams.portfolio-history.v1")),
        (
            "range".to_owned(),
            json!({
                "from": req.request.from.to_rfc3339(),
                "to": req.request.to.to_rfc3339(),
                "endpoints_inclusive": true,
            }),
        ),
        ("interval".to_owned(), json!(req.request.interval.as_str())),
        (
            "timezone".to_owned(),
            json!(req.request.timezone.to_string()),
        ),
        (
            "metric".to_owned(),
            json!(selection::metric_name(req.args.metric)),
        ),
        ("fiats".to_owned(), json!(fiats)),
        ("next".to_owned(), json!(req.next)),
        ("next_command".to_owned(), json!(top_next_command)),
        ("networks".to_owned(), Value::Array(networks)),
    ]);
    if let Some(by) = req.args.by {
        map.insert("by".to_owned(), json!(by.as_str()));
    }
    if let Some(tiers) = consolidated {
        map.insert("consolidated".to_owned(), Value::Array(tiers));
    }
    bounded_render(&Value::Object(map)).map_err(crate::failure::context(
        "portfolio history output is too large or could not be encoded; reduce the range, use a coarser interval or pass a smaller --limit",
    ))
}

fn render_networks(
    series: &[CurrencySeries],
    args: &PortfolioHistoryArgs,
    breakdowns: Option<&BreakdownMap>,
    labels: &BTreeMap<ConnectionId, String>,
    window: PageWindow,
) -> CliResult<Vec<Value>> {
    let Some(primary_series) = series.first() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(primary_series.receipts.len());
    for (net_idx, receipt) in primary_series.receipts.iter().enumerate() {
        let extra_receipts: Vec<(&str, &PortfolioHistoryReceipt)> = series
            .iter()
            .filter_map(|entry| {
                entry
                    .receipts
                    .get(net_idx)
                    .map(|r| (entry.fiat.as_str(), r))
            })
            .collect();
        let sliced = window.slice(&receipt.report.samples);
        let mut samples = Vec::with_capacity(sliced.len());
        for (sample_idx, sample) in sliced.iter().enumerate() {
            let mut val = point(&receipt.network, sample, args, breakdowns)?;
            if series.len() > 1
                && let Some(obj) = val.as_object_mut()
            {
                let mut valuations = Map::new();
                for (fiat_code, fiat_receipt) in &extra_receipts {
                    let fiat_sliced = window.slice(&fiat_receipt.report.samples);
                    if let Some(fs) = fiat_sliced.get(sample_idx) {
                        valuations.insert(
                            (*fiat_code).to_owned(),
                            json!({
                                "status": fs.status().as_str(),
                                "market_rate": market_rate(&fs.price),
                                "amount": selection::amount(fs, args.metric).map(amount_json),
                                "totals": {
                                    "known_basis": amount_json(fs.totals.known_basis),
                                    "unknown_basis_quantity": amount_json(fs.totals.unknown_basis_quantity),
                                    "basis": fs.basis.map(amount_json),
                                    "value": fs.value.map(amount_json),
                                },
                            }),
                        );
                    }
                }
                obj.insert("valuations".to_owned(), Value::Object(valuations));
            }
            samples.push(val);
        }
        let fiats: Vec<&str> = extra_receipts.iter().map(|(code, _)| *code).collect();
        out.push(json!({
            "network": receipt.network,
            "next_command": extra_receipts.iter().find_map(|(_, r)| selection::rate_hint(r)),
            "fiat": receipt.fiat.as_str(),
            "fiats": fiats,
            "unit": selection::unit(args.metric, &receipt.fiat),
            "selection_policy": receipt.policy.first().order().as_str(),
            "gains_policies": crate::report::gains_policy::schedule_json(&receipt.policy),
            "scope": scope_json(&receipt.report.scope),
            "origin": origin_json(&receipt.origin),
            "generation": receipt.generation,
            "root_revision": receipt.root_revision,
            "through": receipt.through.as_ref().map(key_json),
            "history_gaps": receipt.history_gaps,
            "history_gap_quantity": amount_json(receipt.history_gap_quantity),
            "history_gap_wallets": receipt.history_gap_wallets.iter().map(|wallet| {
                json!({
                    "connection_id": wallet.connection_id.to_string(),
                    "connection_label": labels.get(&wallet.connection_id),
                    "gap_count": wallet.gap_count,
                    "quantity": amount_json(wallet.quantity),
                })
            }).collect::<Vec<_>>(),
            "total_samples": receipt.report.samples.len(),
            "coverage_issues": hoisted_coverage_issues(sliced),
            "samples": samples,
        }));
    }
    Ok(out)
}

fn hoisted_coverage_issues(samples: &[PortfolioSample]) -> Vec<Value> {
    let mut seen = BTreeSet::<(&str, &str)>::new();
    let mut out = Vec::new();
    for sample in samples {
        for issue in sample.coverage.issues() {
            if seen.insert((issue.source(), issue.detail())) {
                out.push(json!({"source": issue.source(), "detail": issue.detail()}));
            }
        }
    }
    out
}

fn sample_coverage_json(coverage: &clams_reports::ReportCoverage) -> Value {
    json!({
        "input": input_coverage_name(coverage.input()),
        "status": coverage.status().as_str(),
        "issue_count": coverage.issues().len(),
        "summary": coverage.summary().map(|summary| json!({
            "skipped": summary.skipped(),
            "needs_review": summary.needs_review(),
            "failed": summary.failed(),
            "audit_reference": summary.audit_reference(),
        })),
    })
}

fn point(
    network: &str,
    sample: &PortfolioSample,
    args: &PortfolioHistoryArgs,
    breakdowns: Option<&BreakdownMap>,
) -> CliResult<Value> {
    let mut map = Map::from_iter([
        ("as_of".to_owned(), json!(sample.as_of.to_rfc3339())),
        ("status".to_owned(), json!(sample.status().as_str())),
        (
            "coverage".to_owned(),
            sample_coverage_json(&sample.coverage),
        ),
        ("market_rate".to_owned(), market_rate(&sample.price)),
        (
            "amount".to_owned(),
            json!(selection::amount(sample, args.metric).map(amount_json)),
        ),
        (
            "totals".to_owned(),
            json!({
                "quantity": amount_json(sample.totals.quantity),
                "known_basis": amount_json(sample.totals.known_basis),
                "unknown_basis_quantity": amount_json(sample.totals.unknown_basis_quantity),
                "basis": sample.basis.map(amount_json),
                "value": sample.value.map(amount_json),
            }),
        ),
    ]);
    if let (Some(by), Some(table)) = (args.by, breakdowns) {
        let rows = table
            .get(&(network.to_owned(), sample.as_of))
            .map_or(&[][..], Vec::as_slice);
        map.insert("breakdown".to_owned(), breakdown_json(rows, by)?);
    }
    Ok(Value::Object(map))
}

fn breakdown_json(rows: &[super::breakdown::BreakdownRow], by: PortfolioBy) -> CliResult<Value> {
    let items = rows
        .iter()
        .map(|row| row.to_json(by))
        .collect::<CliResult<Vec<_>>>()?;
    Ok(Value::Array(items))
}

fn market_rate(price: &PortfolioPrice) -> Value {
    let (per_btc, evidence, age_hours) = match price {
        PortfolioPrice::Found { per_btc, evidence } => {
            (Some(*per_btc), Some(evidence.as_str()), None)
        }
        PortfolioPrice::Stale {
            per_btc,
            evidence,
            age_hours,
        } => (Some(*per_btc), Some(evidence.as_str()), Some(*age_hours)),
        PortfolioPrice::Missing | _ => (None, None, None),
    };
    json!({"status": selection::price_name(price), "per_btc": per_btc.map(amount_json), "evidence": evidence, "age_hours": age_hours})
}

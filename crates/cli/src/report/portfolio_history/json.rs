#![doc = "Paginated JSON presentation of scalar portfolio samples and their shared source boundary."]

use std::collections::BTreeSet;

use clams_engine::{PortfolioHistoryReceipt, PortfolioHistoryRequest};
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
    pub window: PageWindow,
    pub next: Option<&'a str>,
}

pub(super) fn render(req: &RenderRequest<'_>) -> CliResult<String> {
    let primary = req
        .series
        .first()
        .map_or(&[][..], |entry| entry.receipts.as_slice());
    let top_next_command = req
        .series
        .iter()
        .flat_map(|entry| entry.receipts.iter())
        .find_map(selection::rate_hint);
    let primary_networks = render_networks(primary, req.args, req.breakdowns, req.window)?;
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
        ("next".to_owned(), json!(req.next)),
        ("next_command".to_owned(), json!(top_next_command)),
        ("networks".to_owned(), Value::Array(primary_networks)),
    ]);
    if let Some(by) = req.args.by {
        map.insert("by".to_owned(), json!(by.as_str()));
    }
    if req.series.len() > 1 {
        let mut currencies = Vec::with_capacity(req.series.len());
        for entry in req.series {
            currencies.push(json!({
                "fiat": entry.fiat.as_str(),
                "networks": render_networks(
                    &entry.receipts,
                    req.args,
                    req.breakdowns,
                    req.window,
                )?,
            }));
        }
        map.insert("currencies".to_owned(), Value::Array(currencies));
    }
    bounded_render(&Value::Object(map)).map_err(crate::failure::context(
        "portfolio history output is too large or could not be encoded; reduce the range, use a coarser interval or pass a smaller --limit",
    ))
}

fn render_networks(
    receipts: &[PortfolioHistoryReceipt],
    args: &PortfolioHistoryArgs,
    breakdowns: Option<&BreakdownMap>,
    window: PageWindow,
) -> CliResult<Vec<Value>> {
    let mut out = Vec::with_capacity(receipts.len());
    for receipt in receipts {
        let sliced = window.slice(&receipt.report.samples);
        let mut samples = Vec::with_capacity(sliced.len());
        for sample in sliced {
            samples.push(point(&receipt.network, sample, args, breakdowns)?);
        }
        out.push(json!({
            "network": receipt.network,
            "next_command": selection::rate_hint(receipt),
            "fiat": receipt.fiat.as_str(),
            "unit": selection::unit(args.metric, &receipt.fiat),
            "selection_policy": receipt.policy.first().order().as_str(),
            "gains_policies": crate::report::gains_policy::schedule_json(&receipt.policy),
            "scope": scope_json(&receipt.report.scope),
            "origin": origin_json(&receipt.origin),
            "generation": receipt.generation,
            "root_revision": receipt.root_revision,
            "through": receipt.through.as_ref().map(key_json),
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

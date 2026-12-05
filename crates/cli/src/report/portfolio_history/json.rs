#![doc = "Paginated JSON presentation of scalar portfolio samples and their shared source boundary."]

use std::collections::BTreeSet;

use clams_engine::{PortfolioHistoryReceipt, PortfolioHistoryRequest};
use clams_reports::portfolio_history::{PortfolioPrice, PortfolioSample};
use serde_json::{Value, json};

use super::selection;
use crate::{
    args::report::PortfolioHistoryArgs,
    report::{
        bounded::bounded_render,
        lots::json::{amount_json, input_coverage_name, key_json, origin_json, scope_json},
        pagination::PageWindow,
    },
    storage::CliResult,
};

pub(super) fn render(
    receipts: &[PortfolioHistoryReceipt],
    request: &PortfolioHistoryRequest,
    args: &PortfolioHistoryArgs,
    window: PageWindow,
    next: Option<&str>,
) -> CliResult<String> {
    let top_next_command = receipts.iter().find_map(selection::rate_hint);
    bounded_render(&json!({
        "schema": "clams.portfolio-history.v1",
        "range": {"from": request.from.to_rfc3339(), "to": request.to.to_rfc3339(), "endpoints_inclusive": true},
        "interval": request.interval.as_str(),
        "timezone": request.timezone.to_string(),
        "metric": selection::metric_name(args.metric),
        "next": next,
        "next_command": top_next_command,
        "networks": receipts.iter().map(|receipt| {
            let sliced = window.slice(&receipt.report.samples);
            json!({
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
                "samples": sliced.iter().map(|sample| point(sample, args)).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
    })).map_err(crate::failure::context("portfolio history output is too large or could not be encoded; reduce the range, use a coarser interval or pass a smaller --limit"))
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

fn point(sample: &PortfolioSample, args: &PortfolioHistoryArgs) -> Value {
    json!({
        "as_of": sample.as_of.to_rfc3339(),
        "status": sample.status().as_str(),
        "coverage": sample_coverage_json(&sample.coverage),
        "market_rate": market_rate(&sample.price),
        "amount": selection::amount(sample, args.metric).map(amount_json),
        "totals": {
            "quantity": amount_json(sample.totals.quantity),
            "known_basis": amount_json(sample.totals.known_basis),
            "unknown_basis_quantity": amount_json(sample.totals.unknown_basis_quantity),
            "basis": sample.basis.map(amount_json),
            "value": sample.value.map(amount_json),
        },
    })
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

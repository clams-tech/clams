#![doc = r" Sync exchange rates from the rate source."]

use std::time::Duration;

use clams_engine::{
    CancellationToken, EngineRead,
    api::{
        PageLimit,
        catalogue::{AssetClass, AssetCursor},
    },
    rates::{RateSyncReceipt, RateSyncRequest},
};
use clams_rates::{
    CurrencyPair, Endpoints, FiatCode, Limits, Outcome, Request, SUPPORTED_FIAT_CODES,
};
use serde_json::{Value, json};

use super::{coverage_json, coverage_text, now_unix_seconds, pair_for};
use crate::{
    args::rates::SyncRatesArgs,
    storage::{CliResult, Output, output},
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
const MAX_RECENT_BYTES: usize = 1024 * 1024;

pub(super) fn run(args: &SyncRatesArgs, cancellation: &CancellationToken) -> CliResult<Output> {
    let endpoints = Endpoints::new(&args.server)?;
    let mut pairs = args
        .fiat
        .iter()
        .map(|code| pair_for(code))
        .collect::<CliResult<Vec<_>>>()?;
    if pairs.is_empty() {
        let engine = crate::book::open()?;
        pairs = default_sync_pairs(&engine.read()?)?;
    }
    let server = args.server.as_str();
    let request = RateSyncRequest::new(
        endpoints,
        Limits::new(REQUEST_TIMEOUT, MAX_ARCHIVE_BYTES, MAX_RECENT_BYTES)?,
        pairs,
        now_unix_seconds()?,
    );
    request.validate()?;
    crate::presentation::notice(&format!("Syncing rates from {server}."))?;
    let mut engine = crate::book::open()?;
    let receipt = engine.sync_rates(&request, cancellation, None)?;
    render(server, &receipt)
}

fn default_sync_pairs(read: &EngineRead<'_>) -> CliResult<Vec<CurrencyPair>> {
    let mut pairs = vec![CurrencyPair::btc_to(crate::setup::reporting_fiat(
        read, None,
    )?)];
    let mut cursor: Option<AssetCursor> = None;
    loop {
        let page = read.assets(cursor.as_ref(), PageLimit::default())?;
        for record in page.items {
            let def = record.definition;
            if def.class == AssetClass::Fiat && SUPPORTED_FIAT_CODES.contains(&def.code.as_str()) {
                let pair = CurrencyPair::btc_to(FiatCode::parse(&def.code)?);
                if !pairs.contains(&pair) {
                    pairs.push(pair);
                }
            }
        }
        let Some(next) = page.next else {
            return Ok(pairs);
        };
        cursor = Some(next);
    }
}

fn render(server: &str, receipt: &RateSyncReceipt) -> CliResult<Output> {
    let attempts = receipt.report.outcomes();
    let failures = attempts
        .iter()
        .filter(|(_request, outcome)| matches!(outcome, Outcome::Failed(_)))
        .count();
    let requests = attempts
        .iter()
        .map(|(request, outcome)| request_json(request, outcome))
        .collect::<Vec<_>>();
    let mut lines = vec![format!(
        "Rate sync against {server} planned at {}: {} requests, {failures} failed",
        super::hour_time(receipt.now),
        attempts.len(),
    )];
    lines.extend(
        attempts
            .iter()
            .map(|(request, outcome)| request_text(request, outcome)),
    );
    lines.extend(receipt.coverage.iter().map(coverage_text));
    let retry_command = retry_sync_command(&receipt.coverage);
    let next_command = receipt.report.has_failures().then_some(retry_command);
    if let Some(command) = next_command.as_deref() {
        lines.push(format!("Next: {command}"));
    }
    let mut rendered = output(
        lines.join("\n"),
        json!({
            "schema": "clams.rates-sync.v1",
            "server": server,
            "planned_hour": super::hour_rfc3339(receipt.now),
            "has_failures": receipt.report.has_failures(),
            "next_command": next_command,
            "requests": requests,
            "coverage": receipt.coverage.iter().map(coverage_json).collect::<Vec<_>>(),
        }),
    )?;
    if failures > 0 {
        rendered.exit_code = 1;
        rendered.report_hint = true;
        rendered.outcome = if failures == attempts.len() {
            crate::storage::CommandOutcome::Failed
        } else {
            crate::storage::CommandOutcome::Partial
        };
    }
    Ok(rendered)
}

fn request_json(request: &Request, outcome: &Outcome) -> Value {
    let (kind, pair, window) = describe(request);
    let result = match outcome {
        Outcome::Stored(count) => json!({"outcome": "stored", "rates": count}),
        Outcome::NotModified => json!({"outcome": "not_modified", "rates": 0}),
        Outcome::Failed(error) => json!({"outcome": "failed", "error": error.to_string()}),
        _ => json!({"outcome": "unknown"}),
    };
    json!({
        "kind": kind,
        "pair": pair,
        "from": window.as_ref().map(|(from, _to)| from),
        "to": window.as_ref().map(|(_from, to)| to),
        "result": result,
    })
}

fn request_text(request: &Request, outcome: &Outcome) -> String {
    let (kind, pair, _window) = describe(request);
    let span = match request {
        Request::Recent(recent) => format!(
            " {} to {}",
            super::hour_time(recent.start()),
            super::hour_time(recent.end())
        ),
        Request::Current(current) => format!(" at {}", super::hour_time(current.at())),
        Request::Archive(_) | _ => String::new(),
    };
    let result = match outcome {
        Outcome::Stored(count) => format!("stored {count} rates"),
        Outcome::NotModified => "up to date (not modified)".to_owned(),
        Outcome::Failed(error) => format!("failed ({error})"),
        _ => "unknown outcome".to_owned(),
    };
    format!("  {kind} {pair}{span}: {result}")
}

fn retry_sync_command(coverage: &[clams_engine::rates::RateCoverage]) -> String {
    if coverage.is_empty() {
        return "clams rates sync".to_owned();
    }
    let codes = coverage
        .iter()
        .map(|entry| entry.pair.quote().as_str())
        .collect::<Vec<_>>()
        .join(",");
    format!("clams rates sync --fiat {codes}")
}

fn describe(request: &Request) -> (&'static str, String, Option<(String, String)>) {
    match request {
        Request::Archive(archive) => ("archive", archive.pair().to_string(), None),
        Request::Recent(recent) => (
            "recent",
            recent.pair().to_string(),
            Some((
                super::hour_rfc3339(recent.start()),
                super::hour_rfc3339(recent.end()),
            )),
        ),
        Request::Current(current) => (
            "current",
            current.pair().to_string(),
            Some((
                super::hour_rfc3339(current.at()),
                super::hour_rfc3339(current.at()),
            )),
        ),
        _ => ("unknown", String::new(), None),
    }
}

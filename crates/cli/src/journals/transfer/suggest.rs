#![doc = "Read-only CLI handler and presentation for `clams journals transfer suggest`."]

use std::fmt::Write as _;

use clams_engine::{Engine, TransferSuggestRequest, TransferSuggestionView};
use clams_journal::decisions::{JournalLine, TransferSuggestPolicy};
use serde_json::{Value, json};

use crate::{
    args::journals::TransferSuggestArgs,
    connection::selector::resolve_connection,
    storage::{CliResult, Output, output},
    table,
};

const EMPTY_MESSAGE: &str = "No unmatched transfer pairs found within the selected window.";
const SECONDS_PER_HOUR: i64 = 3_600;

pub(super) fn run(engine: &Engine, args: &TransferSuggestArgs) -> CliResult<Output> {
    let from = crate::time_input::parse_optional("--from", args.from.as_deref(), None)?;
    let to = crate::time_input::parse_optional("--to", args.to.as_deref(), None)?;
    let connection_filter = args
        .connection
        .as_deref()
        .map(|selector| resolve_connection(engine, selector))
        .transpose()?;
    let read = engine.read()?;
    let asset_id = args
        .asset
        .as_deref()
        .map(|selector| crate::asset::lookup(&read, selector).map(|record| record.definition.id))
        .transpose()?;
    let max_window_seconds = args
        .window_hours
        .checked_mul(SECONDS_PER_HOUR)
        .ok_or("window-hours exceeded supported range")?;
    let request = TransferSuggestRequest {
        from,
        to,
        asset_id,
        policy: TransferSuggestPolicy {
            max_window_seconds,
            max_fee_bps: args.max_fee_bps,
            limit: args.limit,
            connection_filter,
            asset_filter: asset_id,
            from,
            to,
        },
    };
    let report = read.suggest_transfer_links(&request)?;
    present(&report, args)
}

fn present(
    report: &clams_engine::TransferSuggestionsView,
    args: &TransferSuggestArgs,
) -> CliResult<Output> {
    let mut rows = Vec::with_capacity(report.suggestions.len());
    let mut items = Vec::with_capacity(report.suggestions.len());
    let mut first_next_command: Option<String> = None;
    for view in &report.suggestions {
        let next_command = link_next_command(&view.suggestion.from, &view.suggestion.to);
        if first_next_command.is_none() {
            first_next_command = Some(next_command.clone());
        }
        rows.push(human_row(view));
        items.push(item_json(view, &next_command));
    }
    let mut message = table::listing(
        &[
            "Tier",
            "From",
            "To",
            "Asset",
            "Principal",
            "Fee",
            "Delta",
            "Alts",
            "Signals",
        ],
        &rows,
        EMPTY_MESSAGE,
    );
    if !rows.is_empty() && !crate::presentation::plain() {
        if report.truncated {
            write!(
                message,
                "\nMore matches exist; raise --limit or narrow filters with --connection, --asset, --from or --to."
            )?;
        }
        if let Some(command) = first_next_command.as_deref() {
            write!(message, "\nNext: {command}")?;
        }
    }
    output(
        message,
        json!({
            "schema": "clams.journals-transfer-suggest.v1",
            "items": items,
            "truncated": report.truncated,
            "candidates_scanned": report.candidates_scanned,
            "window_hours": args.window_hours,
            "max_fee_bps": args.max_fee_bps,
            "next_command": first_next_command,
        }),
    )
}

fn human_row(view: &TransferSuggestionView) -> Vec<String> {
    let s = &view.suggestion;
    let asset = if view.asset_code == view.arrival_asset_code {
        view.asset_code.clone()
    } else {
        format!("{}->{}", view.asset_code, view.arrival_asset_code)
    };
    let signals = s
        .signals
        .iter()
        .map(|sig| sig.as_str())
        .collect::<Vec<_>>()
        .join(",");
    vec![
        s.tier.as_str().to_owned(),
        view.from_connection_label.clone(),
        view.to_connection_label.clone(),
        asset,
        s.terms.principal.to_string(),
        s.terms.fee.to_string(),
        format_delta(s.time_delta_seconds),
        s.ambiguous_alternatives.to_string(),
        signals,
    ]
}

fn item_json(view: &TransferSuggestionView, next_command: &str) -> Value {
    let s = &view.suggestion;
    json!({
        "tier": s.tier.as_str(),
        "signals": s.signals.iter().map(|sig| sig.as_str()).collect::<Vec<_>>(),
        "ambiguous_alternatives": s.ambiguous_alternatives,
        "from": {
            "journal_id": s.from.journal_id.as_str(),
            "line_id": s.from.line_id.as_str(),
            "connection_id": s.terms.departure_custody.0.to_string(),
            "connection_label": view.from_connection_label,
            "at": s.from_at.to_rfc3339(),
            "amount": s.from_amount.to_string(),
        },
        "to": {
            "journal_id": s.to.journal_id.as_str(),
            "line_id": s.to.line_id.as_str(),
            "connection_id": s.terms.arrival_custody.0.to_string(),
            "connection_label": view.to_connection_label,
            "at": s.to_at.to_rfc3339(),
            "amount": s.to_amount.to_string(),
        },
        "asset_code": view.asset_code,
        "arrival_asset_code": view.arrival_asset_code,
        "principal": s.terms.principal.to_string(),
        "fee": s.terms.fee.to_string(),
        "time_delta_seconds": s.time_delta_seconds,
        "next_command": next_command,
    })
}

fn link_next_command(from: &JournalLine, to: &JournalLine) -> String {
    format!(
        "clams journals transfer link --from-journal {} --from-line {} --to-journal {} --to-line {} --dry-run",
        shell_quote(from.journal_id.as_str()),
        shell_quote(from.line_id.as_str()),
        shell_quote(to.journal_id.as_str()),
        shell_quote(to.line_id.as_str()),
    )
}

fn shell_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_owned();
    }
    if value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'))
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn format_delta(seconds: i64) -> String {
    let sign = if seconds < 0 { "-" } else { "+" };
    let abs = seconds.unsigned_abs();
    let hours = abs / 3_600;
    let minutes = (abs % 3_600) / 60;
    let rem = abs % 60;
    if hours > 0 {
        format!("{sign}{hours}h{minutes}m")
    } else if minutes > 0 {
        format!("{sign}{minutes}m{rem}s")
    } else {
        format!("{sign}{rem}s")
    }
}

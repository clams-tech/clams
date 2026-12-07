#![doc = r" The journal issues commands: paged summaries and exact issue details."]

use std::num::NonZeroU32;

use clams_engine::api::review::ReviewCursor;
use clams_engine::api::{JournalIssue, JournalIssueFilter, PageLimit};
use clams_engine::{Engine, EngineRead, issue_detail};
use serde_json::json;

use crate::{
    args::journals::{IssueIdArgs, IssueListArgs, IssuesArgs, IssuesCommand},
    storage::{CliResult, Output, output, record_output},
    table,
};

mod detail;
mod resolve;

#[doc = "The versioned JSON schema name of a `journals issues list` result."]
const LIST_SCHEMA: &str = "clams.journals-issues-list.v1";

pub(crate) fn run(args: &IssuesArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    match &args.command {
        IssuesCommand::List(args) => list(&engine, args),
        IssuesCommand::Get(args) => get(&engine, args),
        IssuesCommand::Resolve(args) => resolve::run(&mut engine, args),
    }
}

fn list(engine: &Engine, args: &IssueListArgs) -> CliResult<Output> {
    let read = engine.read()?;
    let active = read.fresh_generation()?;
    let cursor: Option<ReviewCursor<String>> =
        crate::presentation::decode_optional_cursor(args.cursor.as_deref(), "journal issue")?;
    let filter = JournalIssueFilter {
        connection: args
            .connection
            .as_deref()
            .map(|selector| crate::connection::selector::resolve_connection(engine, selector))
            .transpose()?,
        kind: args.kind.map(Into::into),
    };
    let page =
        read.journal_issues_filtered(cursor.as_ref(), issue_page_limit(args.limit)?, filter)?;
    let rows = page
        .items
        .iter()
        .map(|issue| {
            let decoded = issue_detail::decode(issue)?;
            summary(&read, issue, &decoded)
        })
        .collect::<CliResult<Vec<_>>>()?;
    let rendered = rows
        .iter()
        .map(|row| {
            vec![
                row.kind.clone(),
                row.connection().to_owned(),
                row.reason.clone(),
                row.event_id.clone().unwrap_or_else(|| "unknown".into()),
                row.id.clone(),
            ]
        })
        .collect::<Vec<_>>();
    let mut message = if crate::presentation::plain() {
        table::render(
            &["Kind", "Connection", "Reason", "Event", "Issue"],
            &rendered,
        )
    } else {
        let mut text = format!(
            "Journal generation {} has {} issue(s) in this page",
            active.generation.0,
            rows.len(),
        );
        if !rendered.is_empty() {
            text.push_str("\n\n");
            text.push_str(&table::render(
                &["Kind", "Connection", "Reason", "Event", "Issue"],
                &rendered,
            ));
        }
        text
    };
    let next = crate::presentation::encode_optional_cursor(page.next.as_ref())?;
    if let Some(cursor) = next.as_deref() {
        crate::presentation::push_continuation(&mut message, cursor);
    }
    output(
        message,
        json!({
            "schema": LIST_SCHEMA,
            "generation": active.generation,
            "total_issues": active.issue_count,
            "items": rows,
            "next": next,
        }),
    )
}

fn get(engine: &Engine, args: &IssueIdArgs) -> CliResult<Output> {
    let read = engine.read()?;
    let active = read.fresh_generation()?;
    let issue = read
        .journal_issue(&args.issue_id)?
        .ok_or("journal issue is not in the active generation")?;
    let decoded = issue_detail::decode(&issue)?;
    let row = summary(&read, &issue, &decoded)?;
    let resolutions = read.issue_resolutions(&issue, &decoded)?;
    let presented = detail::present(&decoded)?;
    let mut lines = vec![
        format!(
            "Issue {} ({}) in journal generation {}",
            row.id, row.kind, active.generation.0,
        ),
        format!("Connection: {}", row.connection()),
        format!("Reason: {}", row.reason),
    ];
    if let Some(event_id) = &row.event_id {
        lines.push(format!("Event: {event_id}"));
    }
    if resolutions.is_empty() {
        let guidance = if matches!(
            decoded,
            clams_engine::issue_detail::IssueDetail::StatementReview(_)
        ) {
            "Fix the malformed row in your CSV and re-import with `clams connection import <CONNECTION> <FILE> --correction EVENT_ID=REVISION`, or delete and re-add the connection."
        } else {
            "No connection-policy remedy is available for this issue; update its source facts or configuration."
        };
        lines.push(guidance.to_owned());
    } else {
        let remedies = resolutions
            .iter()
            .map(|flag| remedy_syntax(flag))
            .collect::<Vec<_>>();
        lines.push(format!(
            "Policy remedies: {}; use journals issues resolve {} with one of them and run journals process afterwards.",
            remedies.join(", "),
            issue.id
        ));
    }
    lines.extend(presented.lines);
    record_output(
        lines.join("\n"),
        json!({
            "schema": "clams.journals-issues-get.v1",
            "generation": active.generation,
            "issue": row,
            "detail": presented.json,
            "resolutions": resolutions,
        }),
    )
}

#[derive(serde::Serialize)]
struct IssueRow {
    id: String,
    kind: String,
    event_id: Option<String>,
    reason: String,
    connection_id: Option<String>,
    connection_label: Option<String>,
    resolutions: Vec<String>,
}

impl IssueRow {
    fn connection(&self) -> &str {
        self.connection_label
            .as_deref()
            .or(self.connection_id.as_deref())
            .unwrap_or("Unknown")
    }
}

#[doc = "One retained issue as reports print it: its id, kind, source event, connection, resolutions and reason."]
pub(crate) fn report_json(
    read: &EngineRead<'_>,
    issue: &JournalIssue,
) -> CliResult<serde_json::Value> {
    let decoded = issue_detail::decode(issue)?;
    let row = summary(read, issue, &decoded)?;
    Ok(serde_json::to_value(row)?)
}

#[doc = "The reason `journals issues list` gives for one retained issue."]
pub(crate) fn report_reason(issue: &JournalIssue) -> CliResult<String> {
    let decoded = issue_detail::decode(issue)?;
    Ok(detail::summary(&decoded, issue.statement_source.as_deref()))
}

fn summary(
    read: &EngineRead<'_>,
    issue: &JournalIssue,
    decoded: &issue_detail::IssueDetail,
) -> CliResult<IssueRow> {
    let descriptor = match issue.connection_id {
        Some(id) => read.connection_descriptor(id)?,
        None => None,
    };
    let reason = detail::summary(decoded, issue.statement_source.as_deref());
    let connection_label =
        descriptor.and_then(|value| value.configuration.map(|record| record.configuration.label));
    let resolutions = read
        .issue_resolutions(issue, decoded)?
        .into_iter()
        .map(str::to_owned)
        .collect();
    Ok(IssueRow {
        id: issue.id.clone(),
        kind: issue.kind.clone(),
        event_id: issue.event_id.as_ref().map(ToString::to_string),
        reason,
        connection_id: issue.connection_id.map(|id| id.to_string()),
        connection_label,
        resolutions,
    })
}

fn issue_page_limit(rows: u32) -> CliResult<PageLimit> {
    Ok(PageLimit::new(
        NonZeroU32::new(rows).ok_or("issue page rows must be positive")?,
    )?)
}

#[doc = "One remedy flag with its value syntax, as journals issues resolve accepts it."]
fn remedy_syntax(flag: &str) -> String {
    let value = match flag {
        "owned" | "complete" => "true|false",
        "purpose" => "PURPOSE",
        _ => "FILE",
    };
    format!("--{flag} {value}")
}

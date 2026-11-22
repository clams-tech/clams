#![doc = r" The journal issues commands: paged summaries and exact issue details."]

use std::num::NonZeroU32;

use clams_engine::{EngineRead, LocalEngine, issue_detail};
use clams_storage_sqlite::api::review::ReviewCursor;
use clams_storage_sqlite::api::{JournalIssue, JournalIssueFilter, PageLimit};
use serde_json::json;

use crate::{
    args::journals::{IssueIdArgs, IssueListArgs, IssuesArgs, IssuesCommand},
    failure::json_context,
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

fn list(engine: &LocalEngine, args: &IssueListArgs) -> CliResult<Output> {
    let read = engine.read()?;
    let Some(active) = read.active_generation()? else {
        return output(
            "No journal generation is published",
            json!({"schema": LIST_SCHEMA, "issues": [], "next": null}),
        );
    };
    let cursor = args
        .cursor
        .as_deref()
        .map(serde_json::from_str::<ReviewCursor<String>>)
        .transpose()
        .map_err(json_context("invalid journal issue cursor"))?;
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
    let mut message = format!(
        "Journal generation {} has {} issue(s) in this page",
        active.generation.0,
        rows.len(),
    );
    if !rendered.is_empty() {
        message.push_str("\n\n");
        message.push_str(&table::render(
            &["Kind", "Connection", "Reason", "Event", "Issue"],
            &rendered,
        ));
    }
    if let Some(next) = &page.next {
        crate::presentation::push_continuation(&mut message, &serde_json::to_string(next)?);
    }
    output(
        message,
        json!({
            "schema": LIST_SCHEMA,
            "generation": active.generation,
            "issues": rows,
            "next": page.next,
        }),
    )
}

fn get(engine: &LocalEngine, args: &IssueIdArgs) -> CliResult<Output> {
    let read = engine.read()?;
    let active = read
        .active_generation()?
        .ok_or("no journal generation is published")?;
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
        lines.push("No connection-policy remedy is available for this issue; update its source facts or configuration.".to_owned());
    } else {
        let remedies = resolutions
            .iter()
            .map(|flag| remedy_syntax(flag))
            .collect::<Vec<_>>();
        lines.push(format!(
            "Policy remedies: {}; use journals issues resolve --issue {} with one of them and run journals process afterwards.",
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
}

impl IssueRow {
    fn connection(&self) -> &str {
        self.connection_label
            .as_deref()
            .or(self.connection_id.as_deref())
            .unwrap_or("Unknown")
    }
}

#[doc = "One retained issue as reports print it: its id, kind, source event and the reason `journals issues list` gives."]
pub(crate) fn report_json(issue: &JournalIssue) -> CliResult<serde_json::Value> {
    Ok(json!({
        "id": issue.id,
        "kind": issue.kind,
        "event_id": issue.event_id.as_ref().map(ToString::to_string),
        "reason": report_reason(issue)?,
    }))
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
    Ok(IssueRow {
        id: issue.id.clone(),
        kind: issue.kind.clone(),
        event_id: issue.event_id.as_ref().map(ToString::to_string),
        reason,
        connection_id: issue.connection_id.map(|id| id.to_string()),
        connection_label,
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

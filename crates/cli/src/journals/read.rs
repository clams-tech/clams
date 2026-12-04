#![doc = "Reads filtered journal pages, exact counts and original versus effective postings."]

mod present;

use clams_engine::api::event_metadata::EventTag;
use clams_engine::api::journal::{JournalPageQuery, JournalReadLimits};
use clams_engine::{Engine, EngineRead};
use clams_ledger::JournalId;
use serde_json::json;

use crate::{
    args::journals::{JournalFilters, JournalGetArgs, JournalListArgs},
    connection::selector::resolve_connection,
    report::journal_entries::parse_bound,
    storage::{CliResult, Output, output, page_limit},
    table,
};

pub(super) fn list(args: &JournalListArgs) -> CliResult<Output> {
    let limit = page_limit(args.limit)?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let mut query = selection(&args.filters, &engine, &read)?;
    query.after = crate::presentation::decode_optional_cursor(args.cursor.as_deref(), "journal")?;
    let limits = JournalReadLimits {
        max_journals: u64::from(limit.rows()),
        ..JournalReadLimits::default()
    };
    let page = read.journals(limits)?.page(&query)?;
    let rows = page
        .items
        .iter()
        .map(|event| present::summary_row(&read, event))
        .collect::<CliResult<Vec<_>>>()?;
    let mut message = table::listing(
        &present::SUMMARY_HEADINGS,
        &rows,
        "No journals match these filters.",
    );
    let next = crate::presentation::encode_optional_cursor(page.next.as_ref())?;
    if let Some(cursor) = next.as_deref() {
        crate::presentation::push_continuation(&mut message, cursor);
    }
    output(
        message,
        json!({
            "schema": "clams.journals-list.v1",
            "items": page.items.iter().map(present::summary_json).collect::<Vec<_>>(),
            "next": next,
        }),
    )
}

pub(super) fn get(args: &JournalGetArgs) -> CliResult<Output> {
    let id = JournalId::new(&args.journal)?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let journals = read.journals(JournalReadLimits::default())?;
    let event = journals
        .get(&id)?
        .ok_or("journal was not found; run journals list to select an ID")?;
    present::detail(&read, &event)
}

pub(super) fn count(args: &JournalFilters) -> CliResult<Output> {
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let query = selection(args, &engine, &read)?;
    let counts = read
        .journals(JournalReadLimits::default())?
        .counts(&query)?;
    let rows = counts
        .by_connection_kind
        .iter()
        .map(|item| {
            Ok(vec![
                crate::connection::selector::label(&read, item.connection_id)?,
                item.kind.clone(),
                item.count.to_string(),
            ])
        })
        .collect::<CliResult<Vec<_>>>()?;
    let message = if crate::presentation::plain() {
        table::render(&["Connection", "Kind", "Count"], &rows)
    } else {
        let mut text = format!("{} matching journal(s)", counts.total);
        if !rows.is_empty() {
            text.push_str("\n\n");
            text.push_str(&table::render(&["Connection", "Kind", "Count"], &rows));
        }
        text
    };
    output(
        message,
        json!({
            "schema": "clams.journals-count.v1",
            "total": counts.total,
            "by_connection_kind": counts.by_connection_kind.iter().map(|item| json!({"connection_id": item.connection_id.to_string(), "kind": item.kind, "count": item.count})).collect::<Vec<_>>(),
        }),
    )
}

#[doc = "Resolves the shared journal filters into the one selection journals list, journals count"]
#[doc = "and report journal-entries apply."]
pub(crate) fn selection(
    args: &JournalFilters,
    engine: &Engine,
    read: &EngineRead<'_>,
) -> CliResult<JournalPageQuery> {
    let mut tags = args
        .tags
        .iter()
        .map(|tag| EventTag::parse(tag).map(|tag| tag.as_str().to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    tags.sort();
    tags.dedup();
    let mut asset_ids = args
        .assets
        .iter()
        .map(|asset| crate::asset::lookup(read, asset).map(|record| record.definition.id))
        .collect::<CliResult<Vec<_>>>()?;
    asset_ids.sort();
    asset_ids.dedup();
    Ok(JournalPageQuery {
        time_from: parse_bound("--from", args.from.as_deref())?,
        time_to: parse_bound("--to", args.to.as_deref())?,
        kind: args.kind.clone(),
        account_id: args
            .account
            .as_deref()
            .map(|account| {
                read.account_by_selector(account)
                    .map(|record| record.definition.id)
            })
            .transpose()?,
        connection_id: args
            .connection
            .as_deref()
            .map(|selector| resolve_connection(engine, selector))
            .transpose()?,
        asset_ids,
        tags,
        note_contains: args.note_contains.clone(),
        ..JournalPageQuery::default()
    })
}

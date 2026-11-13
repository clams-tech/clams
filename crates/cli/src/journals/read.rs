#![doc = "Reads filtered journal pages, exact counts and original versus effective postings."]

mod present;

use clams_engine::{EngineRead, LocalEngine, LocalEngineFactory};
use clams_ledger::JournalId;
use clams_storage_sqlite::api::event_metadata::EventTag;
use clams_storage_sqlite::api::journal::{JournalPageQuery, JournalReadLimits};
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
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let mut query = selection(&args.filters, &engine, &read)?;
    query.after = args
        .cursor
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    let limits = JournalReadLimits {
        max_journals: u64::from(limit.rows()),
        ..JournalReadLimits::default()
    };
    let page = read.journals(limits)?.page(&query)?;
    let rows = page
        .items
        .iter()
        .map(present::summary_row)
        .collect::<Vec<_>>();
    let mut message = table::render(
        &[
            "TIME",
            "KIND",
            "JOURNAL",
            "EVENT",
            "CONNECTIONS",
            "NOTE/TAGS",
        ],
        &rows,
    );
    if let Some(next) = &page.next {
        crate::presentation::push_continuation(&mut message, &serde_json::to_string(next)?);
    }
    output(
        message,
        json!({
            "schema": "clams.journals-list.v1",
            "items": page.items.iter().map(present::summary_json).collect::<Vec<_>>(),
            "next": page.next,
        }),
    )
}

pub(super) fn get(args: &JournalGetArgs) -> CliResult<Output> {
    let id = JournalId::new(&args.journal)?;
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let journals = read.journals(JournalReadLimits::default())?;
    let event = journals
        .get(&id)?
        .ok_or("journal was not found; run journals list to select an ID")?;
    present::detail(&event)
}

pub(super) fn count(args: &JournalFilters) -> CliResult<Output> {
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let query = selection(args, &engine, &read)?;
    let counts = read
        .journals(JournalReadLimits::default())?
        .counts(&query)?;
    let rows = counts
        .by_connection_kind
        .iter()
        .map(|item| {
            vec![
                item.connection_id.to_string(),
                item.kind.clone(),
                item.count.to_string(),
            ]
        })
        .collect::<Vec<_>>();
    output(
        format!(
            "{} matching journal(s)\n\n{}",
            counts.total,
            table::render(&["CONNECTION", "KIND", "COUNT"], &rows)
        ),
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
    engine: &LocalEngine,
    read: &EngineRead<'_>,
) -> CliResult<JournalPageQuery> {
    let mut tags = args
        .tags
        .iter()
        .map(|tag| EventTag::parse(tag).map(|tag| tag.as_str().to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    tags.sort();
    tags.dedup();
    let mut asset_ids = args.assets.clone();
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

#![doc = "Reads filtered journal pages, exact counts and original versus effective postings."]

mod cache;
mod net;
mod present;
pub(crate) use cache::LabelCache;
pub(crate) use net::{
    display_cell as net_display_cell, journal_net_amounts, to_json as net_to_json,
};

use clams_engine::api::event_metadata::EventTag;
use clams_engine::api::journal::{JournalPageQuery, JournalReadLimits};
use clams_engine::{Engine, EngineRead};
use clams_ledger::Decimal;
use serde_json::json;

use crate::{
    args::journals::{JournalCriteria, JournalFilters, JournalGetArgs, JournalListArgs},
    connection::selector::resolve_connection,
    report::journal_entries::parse_bound,
    storage::{CliResult, Output, output, page_limit},
    table,
};

pub(super) fn list(args: &JournalListArgs) -> CliResult<Output> {
    let limit = page_limit(args.limit)?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let fiats = crate::report::fiat::parse_or_configured(&read, &args.fiat)?;
    let mut query = selection(&args.filters, &engine, &read)?;
    query.excluded = args.excluded.into();
    query.order = args.order.into();
    query.after = crate::presentation::decode_optional_cursor(args.cursor.as_deref(), "journal")?;
    let limits = JournalReadLimits {
        max_journals: u64::from(limit.rows()),
        ..JournalReadLimits::default()
    };
    let page = read.journals(limits)?.page(&query)?;
    let mut labels = cache::LabelCache::new(&read)?;
    let mut pricer = crate::report::fiat::FiatPricer::default();
    let plain = crate::presentation::plain();
    let rows = page
        .items
        .iter()
        .map(|event| present::summary_row(&read, &mut labels, &mut pricer, event, &fiats, plain))
        .collect::<CliResult<Vec<_>>>()?;
    let items = page
        .items
        .iter()
        .map(|event| {
            present::summary_json(&read, &mut labels, &mut pricer, event, &fiats, args.summary)
        })
        .collect::<CliResult<Vec<_>>>()?;
    let mut headings: Vec<String> = if plain {
        present::PLAIN_SUMMARY_HEADINGS
            .iter()
            .map(|h| (*h).to_owned())
            .collect()
    } else {
        present::HUMAN_SUMMARY_HEADINGS
            .iter()
            .map(|h| (*h).to_owned())
            .collect()
    };
    if !fiats.is_empty() {
        headings.insert(3, "Fiat".to_owned());
    }
    let heading_refs: Vec<&str> = headings.iter().map(String::as_str).collect();
    let mut message = table::listing(&heading_refs, &rows, "No journals match these filters.");
    let next = crate::presentation::encode_optional_cursor(page.next.as_ref())?;
    if let Some(cursor) = next.as_deref() {
        crate::presentation::push_continuation(&mut message, cursor);
    }
    output(
        message,
        json!({
            "schema": "clams.journals-list.v1",
            "items": items,
            "next": next,
        }),
    )
}

pub(super) fn get(args: &JournalGetArgs) -> CliResult<Output> {
    let engine = crate::book::open()?;
    let connection = args
        .connection
        .as_deref()
        .map(|selector| resolve_connection(&engine, selector))
        .transpose()?;
    let read = engine.read()?;
    let id = crate::metadata::resolve::journal_id(&read, &args.journal, connection)?;
    let fiats = crate::report::fiat::parse_or_configured(&read, &args.fiat)?;
    let journals = read.journals(JournalReadLimits::default())?;
    let event = journals
        .get(&id)?
        .ok_or("journal was not found; run journals list to select an ID")?;
    let counterparts = journals.transfer_counterparts(&id)?;
    present::detail(&read, &event, &counterparts, &fiats)
}

pub(super) fn count(args: &JournalListArgs) -> CliResult<Output> {
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let mut query = selection(&args.filters, &engine, &read)?;
    query.excluded = args.excluded.into();
    let counts = read
        .journals(JournalReadLimits::default())?
        .counts(&query)?;
    let mut rows = Vec::with_capacity(counts.by_connection_kind.len());
    let mut by_connection_kind = Vec::with_capacity(counts.by_connection_kind.len());
    for item in &counts.by_connection_kind {
        let connection_label = crate::connection::selector::label(&read, item.connection_id)?;
        rows.push(vec![
            connection_label.clone(),
            item.kind.clone(),
            item.count.to_string(),
        ]);
        by_connection_kind.push(json!({
            "connection_id": item.connection_id.to_string(),
            "connection_label": connection_label,
            "kind": item.kind,
            "count": item.count,
        }));
    }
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
            "by_connection_kind": by_connection_kind,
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
    selection_with_account(&args.criteria, args.account.as_deref(), engine, read)
}

#[doc = "Resolves shared journal criteria with an explicit optional effective-account selector."]
pub(crate) fn selection_with_account(
    args: &JournalCriteria,
    account: Option<&str>,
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
    let mut tags_any = args
        .tags_any
        .iter()
        .map(|tag| EventTag::parse(tag).map(|tag| tag.as_str().to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    tags_any.sort();
    tags_any.dedup();
    let mut has_fields: Vec<clams_engine::api::event_metadata::EventMetadataField> =
        args.has_fields.iter().copied().map(Into::into).collect();
    has_fields.sort();
    has_fields.dedup();
    let mut asset_ids = args
        .assets
        .iter()
        .map(|asset| crate::asset::lookup(read, asset).map(|record| record.definition.id))
        .collect::<CliResult<Vec<_>>>()?;
    asset_ids.sort();
    asset_ids.dedup();
    let kind = args
        .kind
        .as_deref()
        .map(validate_journal_kind)
        .transpose()?;
    let mut exclude_kinds = args
        .exclude_kinds
        .iter()
        .map(|raw| validate_journal_kind(raw))
        .collect::<CliResult<Vec<_>>>()?;
    exclude_kinds.sort();
    exclude_kinds.dedup();
    let connection_id = args
        .connection
        .as_deref()
        .map(|selector| resolve_connection(engine, selector))
        .transpose()?;
    let event_id = args
        .event_id
        .as_deref()
        .map(|raw| {
            crate::metadata::resolve::event_id_with_connection(read, raw, connection_id)
                .map(|id| id.as_str().to_owned())
        })
        .transpose()?;
    Ok(JournalPageQuery {
        time_from: parse_bound("--from", args.from.as_deref())?,
        time_to: parse_bound("--to", args.to.as_deref())?,
        kind,
        exclude_kinds,
        account_id: account
            .map(|account| {
                read.account_by_selector(account)
                    .map(|record| record.definition.id)
            })
            .transpose()?,
        connection_id,
        asset_ids,
        tags,
        tags_any,
        has_fields,
        event_id,
        note_contains: args.note_contains.clone(),
        search: args.search.clone(),
        min_amount: parse_amount_bound("--min-amount", args.min_amount.as_deref())?,
        max_amount: parse_amount_bound("--max-amount", args.max_amount.as_deref())?,
        ..JournalPageQuery::default()
    })
}

fn validate_journal_kind(raw: &str) -> CliResult<String> {
    let trimmed = raw.trim();
    if clams_journal::JournalKind::is_canonical_stored(trimmed) {
        return Ok(trimmed.to_owned());
    }
    let valid = clams_journal::JournalKind::CANONICAL_STORED.join(", ");
    Err(format!(
        "unknown journal kind `{trimmed}`; valid kinds: {valid} (run `clams journals list --count --json` to see kinds present in this book)"
    )
    .into())
}

fn parse_amount_bound(flag: &str, raw: Option<&str>) -> CliResult<Option<Decimal>> {
    let Some(text) = raw else {
        return Ok(None);
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(format!("{flag} must be a non-negative plain decimal amount").into());
    }
    let parsed = Decimal::from_str_exact(trimmed).map_err(|source| {
        crate::failure::context(format!(
            "{flag} must be a non-negative plain decimal amount"
        ))(source)
    })?;
    if parsed.is_sign_negative() {
        return Err(format!("{flag} must not be negative").into());
    }
    Ok(Some(parsed))
}

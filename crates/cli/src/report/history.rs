#![doc = "Parses and presents the `--tz` time zone shared by calendar, tax-year and gains-policy commands."]

use crate::storage::CliResult;
use clams_engine::EngineRead;
use clams_ledger::{DateTime, Utc, Zone};
use clams_storage_sqlite::api::journal::JournalReadLimits;

pub(super) use clams_engine::balance_history::MAX_HISTORY_SAMPLES;

pub(super) fn timezone(value: &str) -> CliResult<Zone> {
    value.parse().map_err(crate::failure::context(
        "--tz must be UTC, a signed HH:MM fixed offset or an IANA zone name",
    ))
}

#[doc = "Resolves optional `--from`/`--to` history bounds, defaulting omitted endpoints to the book's published journal span."]
pub(super) fn resolve_range(
    read: &EngineRead<'_>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
) -> CliResult<(DateTime<Utc>, DateTime<Utc>)> {
    if let (Some(from), Some(to)) = (from, to) {
        return Ok((from, to));
    }
    let span = read
        .journals(JournalReadLimits::default())?
        .activity_span()?
        .ok_or("the book has no journals to bound the history; pass --from and --to")?;
    Ok((from.unwrap_or(span.first), to.unwrap_or(span.last)))
}

#![doc = "Parses and presents the `--tz` time zone shared by calendar, tax-year and gains-policy commands."]

use crate::storage::CliResult;
use clams_engine::{EngineRead, api::journal::JournalReadLimits};
use clams_ledger::{Timestamp, Zone};

pub(super) use clams_engine::balance_history::MAX_HISTORY_SAMPLES;

pub(super) fn timezone(value: &str) -> CliResult<Zone> {
    value.parse().map_err(crate::failure::context(
        "--tz must be UTC, a signed HH:MM fixed offset or an IANA zone name",
    ))
}

#[doc = "Validates optional `--tz`, `--from`, and `--to`, opens the book, and resolves the effective timezone and bounds."]
pub(super) fn open_with_bounds(
    tz: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
) -> CliResult<(
    clams_engine::Engine,
    Zone,
    Option<Timestamp>,
    Option<Timestamp>,
)> {
    let explicit = tz.map(timezone).transpose()?;
    let _: Option<Timestamp> = crate::time_input::parse_optional("--from", from, explicit)?;
    let _: Option<Timestamp> = crate::time_input::parse_optional("--to", to, explicit)?;
    let engine = crate::book::open()?;
    let timezone = match explicit {
        Some(zone) => zone,
        None => engine.read()?.settings()?.effective_timezone(),
    };
    let parsed_from = crate::time_input::parse_optional("--from", from, Some(timezone))?;
    let parsed_to = crate::time_input::parse_optional("--to", to, Some(timezone))?;
    Ok((engine, timezone, parsed_from, parsed_to))
}

#[doc = "Resolves optional `--from`/`--to` history bounds, defaulting omitted endpoints to the book's published journal span."]
pub(super) fn resolve_range(
    read: &EngineRead<'_>,
    from: Option<Timestamp>,
    to: Option<Timestamp>,
) -> CliResult<(Timestamp, Timestamp)> {
    if let (Some(from), Some(to)) = (from, to) {
        return Ok((from, to));
    }
    let span = read
        .journals(JournalReadLimits::default())?
        .activity_span()?
        .ok_or("the book has no journals to bound the history; pass --from and --to")?;
    Ok((from.unwrap_or(span.first), to.unwrap_or(span.last)))
}

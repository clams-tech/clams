#![doc = "Parses and presents the `--tz` time zone shared by calendar, tax-year and gains-policy commands."]

use crate::storage::CliResult;
use clams_ledger::Zone;

pub(super) use clams_engine::balance_history::MAX_HISTORY_SAMPLES;

pub(super) fn timezone(value: &str) -> CliResult<Zone> {
    value.parse().map_err(crate::failure::context(
        "--tz must be UTC, a signed HH:MM fixed offset or an IANA zone name",
    ))
}

#![doc = "Parses and presents the fixed reporting offset shared by calendar history commands."]

use crate::storage::CliResult;
use clams_ledger::FixedOffset;

pub(super) use clams_engine::balance_history::MAX_HISTORY_SAMPLES;

pub(super) fn timezone(value: &str) -> CliResult<FixedOffset> {
    let value = if value == "UTC" { "+00:00" } else { value };
    value.parse().map_err(crate::failure::context(
        "--tz must be UTC or a valid signed HH:MM fixed offset",
    ))
}

pub(super) fn timezone_text(timezone: FixedOffset) -> String {
    if timezone.local_minus_utc() == 0 {
        "UTC".to_owned()
    } else {
        timezone.to_string()
    }
}

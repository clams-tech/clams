#![doc = r" Bounded reading of connection configuration files."]

use std::path::Path;

use clams_ledger::OnchainSourceId;
use clams_storage_sqlite::api::catalogue::{ConfigurationReason, FieldProblem};
use serde::de::DeserializeOwned;

use crate::{
    failure::{context, json_context},
    storage::CliResult,
};

pub(crate) const MAX_POLICY_FILE_BYTES: usize = 2 * 1024 * 1024;

const MAX_CONFIG_BYTES: usize = 65_536;

pub(super) fn read<T: DeserializeOwned>(path: &Path, kind: &str) -> CliResult<T> {
    let bytes = read_bounded(path, kind, MAX_CONFIG_BYTES)?;

    serde_json::from_slice(&bytes).map_err(json_context(format!(
        "invalid {kind} configuration JSON; see connection configure --help",
    )))
}

pub(super) fn onchain_source_id(text: &str, field: &'static str) -> CliResult<OnchainSourceId> {
    text.parse::<OnchainSourceId>().map_err(|error| {
        context(error.to_string())(ConfigurationReason::field(
            field,
            FieldProblem::Format {
                expected: "a nonnil RFC 4122 UUID naming an onchain source",
            },
        ))
    })
}

pub(super) fn read_text(path: &Path, kind: &str, maximum: usize) -> CliResult<String> {
    String::from_utf8(read_bounded(path, kind, maximum)?)
        .map_err(context(format!("{kind} must be UTF-8")))
}

pub(crate) fn read_bytes(path: &Path, kind: &str, maximum: usize) -> CliResult<Vec<u8>> {
    let bytes = crate::presentation::read_up_to(path, u64::try_from(maximum)?.saturating_add(1))?;
    if bytes.len() > maximum {
        return Err(format!("{kind} exceeds the {maximum}-byte input limit").into());
    }
    Ok(bytes)
}

fn read_bounded(path: &Path, kind: &str, maximum: usize) -> CliResult<Vec<u8>> {
    let bytes = crate::presentation::read_up_to(path, u64::try_from(maximum)?.saturating_add(1))?;
    if bytes.len() > maximum {
        return Err(format!("{kind} configuration exceeds the {maximum}-byte input limit").into());
    }
    Ok(bytes)
}

#![doc = r" Bounded reading of connection configuration files."]

use std::path::Path;

use clams_engine::Engine;
use clams_engine::api::catalogue::{ConfigurationReason, FieldProblem, OnchainChain};
use clams_ledger::OnchainSourceId;
use serde::de::DeserializeOwned;

use crate::{failure::context, storage::CliResult};

pub(crate) const MAX_POLICY_FILE_BYTES: usize = 2 * 1024 * 1024;

const MAX_CONFIG_BYTES: usize = 65_536;

pub(super) fn read<T: DeserializeOwned>(path: &Path, kind: &str, title: &str) -> CliResult<T> {
    let bytes = read_bytes(path, &format!("{kind} configuration"), MAX_CONFIG_BYTES)?;

    crate::config::decode(
        &bytes,
        &format!("{title} configuration"),
        &["connection", "add", kind],
        None,
    )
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

#[doc = r" The supplied `source_id`, or when omitted the only live onchain source on `chain`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a malformed `source_id`, or an omitted one when no source or several sources"]
#[doc = r" serve `chain`."]
pub(super) fn settings_source_id(
    engine: &Engine,
    source_id: Option<&str>,
    chain: OnchainChain,
) -> CliResult<OnchainSourceId> {
    match source_id {
        Some(text) => resolve_config_source_id(engine, text, "source_id"),
        None => Ok(engine
            .read()?
            .default_onchain_source(chain, "source_id in the settings")?),
    }
}

#[doc = r" A node's supplied `field`, or when omitted the only live Bitcoin source."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a malformed UUID or unknown label, or an omitted one when no Bitcoin source or several serve the"]
#[doc = r" node, telling the user to set `setting`."]
pub(super) fn node_source_id(
    engine: &Engine,
    source_id: Option<&str>,
    field: &'static str,
    setting: &'static str,
) -> CliResult<OnchainSourceId> {
    match source_id {
        Some(text) => resolve_config_source_id(engine, text, field),
        None => Ok(engine
            .read()?
            .default_onchain_source(OnchainChain::Bitcoin, setting)?),
    }
}

fn resolve_config_source_id(
    engine: &Engine,
    text: &str,
    field: &'static str,
) -> CliResult<OnchainSourceId> {
    if let Some(record) = engine.read()?.onchain_source_by_label(text)? {
        return Ok(record.definition.id);
    }
    onchain_source_id(text, field)
}

pub(super) fn read_text(path: &Path, kind: &str, maximum: usize) -> CliResult<String> {
    String::from_utf8(read_bytes(path, kind, maximum)?)
        .map_err(context(format!("{kind} must be UTF-8")))
}

pub(super) fn source_flag(
    engine: &Engine,
    selector: Option<&str>,
    chain: OnchainChain,
) -> CliResult<OnchainSourceId> {
    resolve_source_flag(engine, selector, chain, "--source").map_err(context(format!(
        "could not select a {chain} source; run clams onchain list and pass --source UUID_OR_LABEL, or register one with clams onchain add --chain {chain}"
    )))
}

#[doc = "Resolves a CLI `--source` flag on a Lightning node by UUID or exact label, or defaults to the only Bitcoin source."]
pub(super) fn node_source_flag(
    engine: &Engine,
    selector: Option<&str>,
    setting: &'static str,
) -> CliResult<OnchainSourceId> {
    resolve_source_flag(engine, selector, OnchainChain::Bitcoin, setting)
}

fn resolve_source_flag(
    engine: &Engine,
    selector: Option<&str>,
    chain: OnchainChain,
    setting: &'static str,
) -> CliResult<OnchainSourceId> {
    let read = engine.read()?;
    let Some(text) = selector else {
        return Ok(read.default_onchain_source(chain, setting)?);
    };
    if let Ok(record) = crate::onchain::selector::lookup(&read, text) {
        return Ok(record.definition.id);
    }
    if let Ok(id) = text.parse::<OnchainSourceId>()
        && read.onchain_source_by_label(text)?.is_none()
    {
        return Ok(id);
    }
    crate::onchain::selector::lookup(&read, text).map(|record| record.definition.id)
}

pub(crate) fn read_bytes(path: &Path, kind: &str, maximum: usize) -> CliResult<Vec<u8>> {
    let bytes = crate::presentation::read_up_to(path, u64::try_from(maximum)?.saturating_add(1))
        .map_err(context(format!("cannot read the {kind}")))?;
    if bytes.len() > maximum {
        return Err(format!("{kind} exceeds the {maximum}-byte input limit").into());
    }
    Ok(bytes)
}

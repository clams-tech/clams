#![doc = r" Import of mapped Custom statements."]

mod folder;
mod mapped;
mod preview;
pub(super) mod settings;
pub(crate) mod template;

use clams_engine::CustomImportError;
use clams_source::csv_mapping::{StatementMapping, decode_statement_mapping};
use clams_source::custom::{CustomCsvMapping, CustomMappingError};

use super::{now_millis, selector, statement};
use crate::{
    args::connection::import::ImportArgs,
    storage::{CliResult, Output},
};
use mapped::Target;

pub(super) fn import(args: &ImportArgs) -> CliResult<Output> {
    let corrections = args
        .corrections
        .iter()
        .map(|value| statement::correction(value))
        .collect::<Result<Vec<_>, _>>()?;
    let imported_at_millis = now_millis()?;
    let mut engine = crate::book::open()?;
    let owner = selector::resolve_connection(&engine, &args.connection)?;
    let (mapping_json, format) = mapping(&engine, owner, args)?;
    let target = mapped::resolve_target(&engine, owner, args, mapping_json, format)?;
    if folder::is_directory(&args.input)? {
        return folder::import(
            &mut engine,
            &target,
            &args.input,
            imported_at_millis,
            &corrections,
            args.confirm.dry_run,
        );
    }
    let original = statement::read_bounded(&args.input)?;
    if args.confirm.dry_run {
        let preview =
            mapped::preview_value(&engine, &target, original, imported_at_millis, &corrections)?;
        return mapped::preview(preview, matches!(target, Target::Lightning { .. }));
    }
    if let Target::Lightning {
        connection_id,
        network,
        mapping,
    } = &target
    {
        return mapped::lightning(
            &mut engine,
            *connection_id,
            *network,
            &original,
            mapping,
            &corrections,
            args.confirm,
        );
    }
    let (family, source, receipt) = mapped::import_statement(
        &mut engine,
        &target,
        original,
        imported_at_millis,
        &corrections,
    )?;
    statement::import_output(family, source, imported_at_millis, &receipt)
}

#[doc = r" The mapping an import into `owner` reads, decoded, after rejecting flags it does not use:"]
#[doc = r" a Custom connection's saved mapping, or a draft one for a preview, else the supplied one."]
fn mapping(
    engine: &clams_engine::Engine,
    owner: clams_ledger::ConnectionId,
    args: &ImportArgs,
) -> CliResult<(String, StatementMapping)> {
    let mapping_json = match settings::saved(&engine.read()?, owner)? {
        Some(_) if args.mapping.is_given() && !args.confirm.dry_run => {
            return Err(format!("Custom connection {owner} imports with its saved mapping; preview a draft with --dry-run --mapping FILE, then save it with clams connection update {owner} --mapping FILE").into());
        }
        Some(saved) if !args.mapping.is_given() => saved,
        Some(_) | None => template::mapping_text(&args.mapping)?,
    };
    let format = decode_statement_mapping(mapping_json.as_bytes())
        .map_err(|error| import_error(CustomImportError::Mapping(error), &mapping_json))?;
    let wallet = matches!(
        format,
        StatementMapping::Onchain(_) | StatementMapping::Liquid(_)
    );
    if args.hydrate && !wallet {
        return Err("--hydrate applies to an onchain or liquid mapping".into());
    }
    if args.network.is_some() && matches!(format, StatementMapping::Onchain(_)) {
        return Err("an onchain import uses the wallet's network; omit --network".into());
    }
    Ok((mapping_json, format))
}

pub(super) fn import_error(error: CustomImportError, mapping: &str) -> Box<dyn std::error::Error> {
    let CustomImportError::Mapping(fault) = error else {
        return error.into();
    };
    if matches!(fault, CustomMappingError::Syntax(_))
        && let Ok(document) = serde_json::from_str::<serde_json::Value>(mapping)
        && document.get("format").is_none()
        && let Err(detail) = crate::config::decode::<CustomCsvMapping>(
            mapping.as_bytes(),
            "custom CSV mapping",
            &["connection", "import"],
            None,
        )
    {
        return detail;
    }
    crate::failure::context(
        "invalid custom CSV mapping; run clams config connection import for the fields and a matching CSV example",
    )(fault)
}

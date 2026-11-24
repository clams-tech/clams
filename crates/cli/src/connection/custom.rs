#![doc = r" Import of mapped Custom statements."]

mod mapped;

use clams_core::custom::{CustomStatementContext, CustomTradeContext};
use clams_engine::{
    CustomImportError, StandardCustomImportRequest, connections::UnregisteredBitcoinAsset,
};
use clams_ledger::AssetId;
use clams_source::csv_mapping::{StatementMapping, decode_statement_mapping};
use clams_source::custom::{CustomCsvMapping, CustomMappingError, MAX_CUSTOM_MAPPING_BYTES};

use super::{config_file, now_millis, selector, statement};
use crate::{
    args::connection::custom::CustomImportArgs,
    storage::{CliResult, Output},
};

pub(super) fn import(args: &CustomImportArgs) -> CliResult<Output> {
    let trade = args
        .usd_asset
        .as_deref()
        .map(str::parse::<AssetId>)
        .transpose()?
        .map(|quote_asset| CustomTradeContext {
            quote_asset,
            quote_precision: 2,
        });
    let corrections = args
        .corrections
        .iter()
        .map(|value| statement::correction(value))
        .collect::<Result<Vec<_>, _>>()?;
    let mapping_json = mapping(args)?;
    let format = decode_statement_mapping(mapping_json.as_bytes())
        .map_err(|error| import_error(CustomImportError::Mapping(error), &mapping_json))?;
    if args.hydrate.is_some()
        && !matches!(
            format,
            StatementMapping::Onchain(_) | StatementMapping::Liquid(_)
        )
    {
        return Err("--hydrate applies to an onchain or liquid mapping".into());
    }
    if trade.is_some()
        && !matches!(
            format,
            StatementMapping::Custom(_) | StatementMapping::River(_)
        )
    {
        return Err("--usd-asset applies to managed exchanges only".into());
    }
    let imported_at_millis = now_millis()?;
    let mut engine = crate::book::open()?;
    let owner = selector::resolve_connection(&engine, &args.connection)?;
    let bind_bitcoin = |engine: &clams_engine::Engine| -> CliResult<StandardCustomImportRequest> {
        let bitcoin_asset = engine
            .read()?
            .native_bitcoin_asset()?
            .ok_or(UnregisteredBitcoinAsset)?;
        if trade
            .as_ref()
            .is_some_and(|binding| binding.quote_asset == bitcoin_asset)
        {
            return Err("--usd-asset must differ from the built-in BTC asset".into());
        }
        Ok(StandardCustomImportRequest {
            imported_at_millis,
            original: statement::read_bounded(&args.input)?,
            context: CustomStatementContext {
                owned_connection: owner,
                bitcoin_asset,
                network: args
                    .network
                    .ok_or("supply --network for a Bitcoin or Lightning import")?,
                trade,
                quote_assets: std::collections::BTreeMap::new(),
            },
            mapping_json,
            corrections: corrections.clone(),
        })
    };
    match format {
        StatementMapping::Custom(_) => {
            let request = bind_bitcoin(&engine)?;
            if args.preview {
                return mapped::preview(engine.preview_standard_custom_statement(&request)?);
            }
            let receipt = engine
                .import_standard_custom_statement(&request)
                .map_err(|error| import_error(error, &request.mapping_json))?;
            statement::import_output("Custom", "custom-csv", imported_at_millis, &receipt)
        }
        StatementMapping::River(columns) => {
            let request = bind_bitcoin(&engine)?;
            mapped::river(&mut engine, request, &columns, args.preview)
        }
        StatementMapping::Phoenix(columns) => {
            let request = bind_bitcoin(&engine)?;
            mapped::phoenix(&mut engine, request, &columns, args.preview)
        }
        StatementMapping::Lightning(columns) => {
            let request = bind_bitcoin(&engine)?;
            mapped::lightning(&mut engine, &request, &columns, args.preview)
        }
        StatementMapping::Onchain(columns) => {
            let request = bind_bitcoin(&engine)?;
            mapped::onchain(&mut engine, &request, &columns, args)
        }
        StatementMapping::Liquid(columns) => mapped::liquid(
            &mut engine,
            args,
            owner,
            &columns,
            &corrections,
            imported_at_millis,
        ),
    }
}

fn mapping(args: &CustomImportArgs) -> CliResult<String> {
    if let Some(path) = &args.mapping {
        return config_file::read_text(path, "Custom mapping", MAX_CUSTOM_MAPPING_BYTES);
    }
    let id = args
        .template
        .as_ref()
        .ok_or("supply --mapping FILE or --template ID")?;
    let found = clams_engine::plugins::installed_plugin(&crate::args::plugins_dir(), id)?
        .ok_or_else(|| {
            format!(
                "CSV template {id} is not installed; install its TOML with clams-cli plugin install"
            )
        })?;
    let manifest = found.manifest();
    manifest.csv_mapping().map(str::to_owned).ok_or_else(|| {
        format!(
            "plugin {id} is a {} plugin; use a CSV template from plugin list",
            manifest.kind()
        )
        .into()
    })
}

fn import_error(error: CustomImportError, mapping: &str) -> Box<dyn std::error::Error> {
    let CustomImportError::Mapping(fault) = error else {
        return error.into();
    };
    if matches!(fault, CustomMappingError::Syntax(_))
        && let Ok(document) = serde_json::from_str::<serde_json::Value>(mapping)
        && document.get("format").is_none()
        && let Err(detail) = crate::config::decode::<CustomCsvMapping>(
            mapping.as_bytes(),
            "custom CSV mapping",
            &["connection", "import", "custom"],
            None,
        )
    {
        return detail;
    }
    crate::failure::context(
        "invalid custom CSV mapping; run clams-cli config connection import custom for the fields and a matching CSV example",
    )(fault)
}

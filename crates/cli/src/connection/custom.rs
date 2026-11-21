#![doc = r" Import of mapped Custom statements."]

use clams_core::custom::{CustomStatementContext, CustomTradeContext};
use clams_engine::{
    CustomImportError, StandardCustomImportRequest, connections::UnregisteredBitcoinAsset,
};
use clams_ledger::AssetId;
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
    let original = statement::read_bounded(&args.input)?;
    let imported_at_millis = now_millis()?;
    let mut engine = crate::book::open()?;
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
    let context = CustomStatementContext {
        owned_connection: selector::resolve_connection(&engine, &args.connection)?,
        bitcoin_asset,
        network: args.network,
        trade,
    };
    let request = StandardCustomImportRequest {
        imported_at_millis,
        original,
        context,
        mapping_json,
        corrections,
    };
    let receipt = engine
        .import_standard_custom_statement(&request)
        .map_err(|error| import_error(error, &request.mapping_json))?;
    statement::import_output("Custom", "custom-csv", imported_at_millis, &receipt)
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

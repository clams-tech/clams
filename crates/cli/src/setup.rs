#![doc = "Prepares a book with a reporting fiat and reusable Bitcoin onchain sources."]

mod choices;
pub(crate) use choices::asset as reporting_asset;
mod prompt;

use clams_chart::{StandardAccount, validate_standard_accounts};
use clams_engine::{EngineRead, LocalEngine, LocalEngineFactory, Root};
use clams_rates::FiatCode;
use clams_storage_sqlite::api::catalogue::{CatalogueChangeSet, CatalogueMutation};
use serde_json::json;

use crate::{
    args::setup::SetupArgs,
    chart::persisted_chart,
    storage::{CliResult, Output, record_output},
};

pub(crate) fn reporting_fiat(read: &EngineRead<'_>, explicit: Option<&str>) -> CliResult<FiatCode> {
    if let Some(code) = explicit {
        return Ok(FiatCode::parse(code)?);
    }
    let id = read.root_info()?.reporting_currency.ok_or("no reporting currency is selected; run clams-cli settings set --fiat CODE, or pass --fiat CODE for this command")?;
    let record = read
        .asset(id)?
        .ok_or("selected reporting currency is absent; run clams-cli settings set --fiat CODE")?;
    Ok(FiatCode::parse(&record.definition.code)?)
}

pub(crate) fn run(args: &SetupArgs, json_output: bool) -> CliResult<Output> {
    let existing = if Root::has_manifest(&crate::args::data_root())? {
        Some(crate::book::open()?)
    } else {
        None
    };
    let read = existing.as_ref().map(LocalEngine::read).transpose()?;
    if let Some(read) = &read {
        validate_chart(read)?;
    }
    let interactive = prompt::enabled(args.no_input, json_output);
    let fiat = choices::fiat(args, read.as_ref(), interactive)?;
    let (asset, add_asset) = choices::asset(read.as_ref(), &fiat)?;
    let mut sources = choices::sources(read.as_ref())?;
    let new_source = choices::source(args, &sources, interactive)?;
    let previous = read
        .as_ref()
        .map(EngineRead::root_info)
        .transpose()?
        .and_then(|info| info.reporting_currency);
    let mut changes = Vec::new();
    if add_asset {
        changes.push(CatalogueMutation::PutAsset {
            definition: asset.clone(),
        });
    }
    if let Some(definition) = new_source {
        changes.push(CatalogueMutation::PutOnchainSource {
            definition: definition.clone(),
        });
        sources.push(definition);
    }
    if previous != Some(asset.id) {
        changes.push(CatalogueMutation::SetReportingCurrency { id: asset.id });
    }
    drop(read);
    let mut engine = match existing {
        Some(engine) => engine,
        None => {
            LocalEngine::open_or_create(&crate::args::data_root(), &LocalEngineFactory::default())?
        }
    };
    if !changes.is_empty() {
        engine.apply_catalogue(&CatalogueChangeSet { changes })?;
    }
    let info = engine.read()?.root_info()?;
    let source_rows = sources.iter().map(|source| json!({"id": source.id.to_string(), "label": source.label, "kind": source.settings.kind().as_str()})).collect::<Vec<_>>();
    let source_text = sources
        .iter()
        .map(|source| {
            format!(
                "  {} ({}, {})",
                source.label,
                source.settings.kind().as_str(),
                source.id
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let fiat = fiat.as_str();
    record_output(
        format!(
            "Book is ready at {}\nReporting currency: {fiat}\nBitcoin onchain sources:\n{source_text}\n\nNext: run clams-cli connection add --help to choose a connection. Wallets can use the only matching onchain source automatically. The registration receipt gives the next command.\nRun rates sync to download BTC-{fiat} rates, and journals process after syncing your connections.",
            engine.root_path().display()
        ),
        json!({"schema":"clams.setup.v1", "status":"ready", "next_command":"clams-cli connection add --help", "root":engine.root_path(), "root_id":info.root_id.to_string(), "fiat":fiat, "fiat_asset_id":asset.id.to_string(), "onchain_sources":source_rows}),
    )
}

fn validate_chart(read: &EngineRead<'_>) -> CliResult<()> {
    validate_standard_accounts(&persisted_chart(read)?, &StandardAccount::ALL).map_err(|error| {
        format!("book conflicts with standard chart v1: {error}; no accounts were changed").into()
    })
}

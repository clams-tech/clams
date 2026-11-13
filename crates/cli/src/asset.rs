#![doc = r"Shared asset catalogue creation, editing, lookup and native pagination."]

mod definition;
mod valuation;

use clams_engine::{CatalogueCommit, EngineRead, LocalEngine, LocalEngineFactory};
use clams_ledger::{AssetId, Revision};
use clams_storage_sqlite::api::catalogue::{AssetCursor, AssetRecord};
use clams_storage_sqlite::api::next_revision;
use serde_json::json;

use crate::args::asset::{
    AddAssetArgs, AssetArgs, AssetCommand, DeleteAssetArgs, GetAssetArgs, ListAssetsArgs,
    UpdateAssetArgs,
};
use crate::storage::{CliResult, Output, output, page_limit, record_output};
use crate::write_status::WriteStatus;

pub(crate) fn run(args: AssetArgs) -> CliResult<Output> {
    match args.command {
        AssetCommand::Add(args) => add(&args),
        AssetCommand::Update(args) => update(&args),
        AssetCommand::List(args) => list(&args),
        AssetCommand::Get(args) => get(&args),
        AssetCommand::Delete(args) => delete(&args),
    }
}

fn add(args: &AddAssetArgs) -> CliResult<Output> {
    let definition = definition::new(args)?;
    let mut engine =
        LocalEngine::open_or_create(&crate::args::data_root(), &LocalEngineFactory::default())?;
    if engine.read()?.asset_by_code(&definition.code)?.is_some() {
        return Err(format!(
            "asset code {} already exists; use asset update --asset {} to edit it",
            definition.code, definition.code
        )
        .into());
    }
    let (root_revision, _) = engine.put_asset(&definition, CatalogueCommit::Apply)?;
    let record = lookup(&engine.read()?, &definition.id.to_string())?;
    asset_output(
        "Added asset",
        "clams.asset-add.v1",
        &record,
        root_revision,
        Some(WriteStatus::Applied),
    )
}

fn update(args: &UpdateAssetArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let stored = lookup(&engine.read()?, &args.asset)?;
    let definition = definition::updated(&stored.definition, args)?;
    let clear = &args.clear;
    if clear.clear_issuer || clear.clear_reference || clear.clear_aliases {
        crate::presentation::confirm_removal(
            args.removal,
            &format!("clearing details of asset {}", stored.definition.code),
        )?;
    }
    if args.removal.dry_run {
        let (root_revision, changed) = engine.put_asset(&definition, CatalogueCommit::Preview)?;
        let revision = if changed {
            next_revision(stored.revision)?
        } else {
            stored.revision
        };
        return asset_output(
            "Dry run: proposed asset",
            "clams.asset-update.v1",
            &AssetRecord {
                definition,
                revision,
            },
            root_revision,
            Some(WriteStatus::DryRun {
                would_change: changed,
            }),
        );
    }
    let (root_revision, changed) = engine.put_asset(&definition, CatalogueCommit::Apply)?;
    let record = lookup(&engine.read()?, &definition.id.to_string())?;
    asset_output(
        if changed {
            "Updated asset"
        } else {
            "Unchanged asset"
        },
        "clams.asset-update.v1",
        &record,
        root_revision,
        Some(WriteStatus::committed(changed)),
    )
}

fn delete(args: &DeleteAssetArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let record = lookup(&engine.read()?, &args.asset)?;
    let definition = &record.definition;
    crate::presentation::confirm_removal(
        args.removal,
        &format!("deleting asset {} ({})", definition.code, definition.id),
    )?;
    let (verb, status, commit) = if args.removal.dry_run {
        (
            "Dry run: can delete asset",
            WriteStatus::DryRun { would_change: true },
            CatalogueCommit::Preview,
        )
    } else {
        (
            "Deleted asset",
            WriteStatus::Applied,
            CatalogueCommit::Apply,
        )
    };
    let root_revision = engine.delete_asset(definition.id, commit)?;
    asset_output(
        verb,
        "clams.asset-delete.v1",
        &record,
        root_revision,
        Some(status),
    )
}

fn get(args: &GetAssetArgs) -> CliResult<Output> {
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let record = lookup(&read, &args.asset)?;
    asset_output(
        "Asset",
        "clams.asset-get.v1",
        &record,
        read.root_info()?.data_revision,
        None,
    )
}

fn list(args: &ListAssetsArgs) -> CliResult<Output> {
    let cursor: Option<AssetCursor> = args
        .cursor
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let page = read.assets(cursor.as_ref(), page_limit(args.limit)?)?;
    let rows = page
        .items
        .iter()
        .map(|record| {
            let definition = &record.definition;
            vec![
                definition.code.clone(),
                definition.id.to_string(),
                definition.label.clone(),
                definition.class.as_str().to_owned(),
                definition.unit.as_str().to_owned(),
                definition.precision.to_string(),
            ]
        })
        .collect::<Vec<_>>();
    let mut message = crate::table::render(
        &["CODE", "ID", "LABEL", "CLASS", "UNIT", "PRECISION"],
        &rows,
    );
    if let Some(next) = &page.next {
        crate::presentation::push_continuation(&mut message, &serde_json::to_string(next)?);
    }
    output(
        message,
        json!({"schema": "clams.asset-list.v1", "assets": page.items, "next": page.next, "root_revision": read.root_info()?.data_revision}),
    )
}

fn lookup(read: &EngineRead<'_>, selector: &str) -> CliResult<AssetRecord> {
    let by_code = read.asset_by_code(selector)?;
    let by_id = if let Ok(id) = selector.parse::<AssetId>() {
        read.asset(id)?
    } else {
        None
    };
    if let (Some(code), Some(id)) = (&by_code, &by_id)
        && code.definition.id != id.definition.id
    {
        return Err(format!(
            "asset selector {selector} is ambiguous: its code names asset {} and its UUID names asset {}; run asset list and use another exact code or UUID",
            code.definition.id, id.definition.id
        ).into());
    }
    by_code.or(by_id).ok_or_else(|| {
        format!("asset {selector} was not found; run asset list to find its UUID or exact code")
            .into()
    })
}

#[doc = "Presents one asset record; a write passes its status, a read passes none."]
fn asset_output(
    verb: &str,
    schema: &str,
    record: &AssetRecord,
    root_revision: Revision,
    status: Option<WriteStatus>,
) -> CliResult<Output> {
    let value = json!({"schema": schema, "asset": record, "root_revision": root_revision});
    let value = match status {
        Some(status) => status.with(value),
        None => value,
    };
    let definition = &record.definition;
    record_output(
        format!(
            "{verb} {} ({})\nLabel: {}\nClass: {}\nUnit: {}\nPrecision: {}\nDisplay precision: {}\nValuation: {}\nIssuer: {}\nReference: {}\nAliases: {}",
            definition.code,
            definition.id,
            definition.label,
            definition.class.as_str(),
            definition.unit.as_str(),
            definition.precision,
            definition.display_precision,
            serde_json::to_string(&definition.valuation_policy)?,
            serde_json::to_string(&definition.issuer)?,
            serde_json::to_string(&definition.reference)?,
            serde_json::to_string(&definition.aliases)?
        ),
        value,
    )
}

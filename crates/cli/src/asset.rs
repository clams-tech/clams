#![doc = r"Shared asset catalogue creation, editing, lookup and native pagination."]

mod definition;
mod valuation;

use clams_engine::{CatalogueCommit, EngineRead};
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
    let mut engine = crate::book::open()?;
    let definition = {
        let read = engine.read()?;
        definition::new(&read, args)?
    };
    if engine.read()?.asset_by_code(&definition.code)?.is_some() {
        return Err(format!(
            "asset code {} already exists; use asset update {} to edit it",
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
    let mut engine = crate::book::open()?;
    let (stored, definition) = {
        let read = engine.read()?;
        let stored = lookup(&read, &args.asset)?;
        let definition = definition::updated(&read, &stored.definition, args)?;
        (stored, definition)
    };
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
    let mut engine = crate::book::open()?;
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
    let engine = crate::book::open()?;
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
    let cursor: Option<AssetCursor> =
        crate::presentation::decode_optional_cursor(args.cursor.as_deref(), "asset")?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let page = read.assets(cursor.as_ref(), page_limit(args.limit)?)?;
    let rows = page
        .items
        .iter()
        .map(|record| {
            let definition = &record.definition;
            vec![
                definition.code.clone(),
                definition.label.clone(),
                definition.class.as_str().to_owned(),
                definition.unit.as_str().to_owned(),
                definition.precision.to_string(),
                definition.id.to_string(),
            ]
        })
        .collect::<Vec<_>>();
    let mut message = crate::table::render(
        &["Code", "Label", "Class", "Unit", "Precision", "ID"],
        &rows,
    );
    let next = crate::presentation::encode_optional_cursor(page.next.as_ref())?;
    if let Some(cursor) = next.as_deref() {
        crate::presentation::push_continuation(&mut message, cursor);
    }
    output(
        message,
        json!({"schema": "clams.asset-list.v1", "assets": page.items, "next": next, "root_revision": read.root_info()?.data_revision}),
    )
}

#[doc = "Resolves an asset selector by UUID or exact code, letting valid unregistered UUIDs reach engine validation."]
pub(crate) fn resolve_id(read: &EngineRead<'_>, selector: &str) -> CliResult<AssetId> {
    if let Ok(record) = lookup(read, selector) {
        return Ok(record.definition.id);
    }
    if let Ok(id) = selector.parse::<AssetId>()
        && read.asset_by_code(selector)?.is_none()
    {
        return Ok(id);
    }
    lookup(read, selector).map(|record| record.definition.id)
}

#[doc = "The asset an exact code or UUID names; a selector naming two different assets is ambiguous."]
pub(crate) fn lookup(read: &EngineRead<'_>, selector: &str) -> CliResult<AssetRecord> {
    let by_code = read.asset_by_code(selector)?;
    let by_id = if let Ok(id) = selector.parse::<AssetId>() {
        read.asset(id)?
    } else {
        None
    };
    crate::selector::exact(
        selector,
        &crate::selector::Terms {
            kind: "asset",
            short_kind: "asset",
            name: "code",
            list: "asset",
            exact_name: "exact code",
        },
        by_code,
        by_id,
        |record| record.definition.id,
    )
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

#![doc = "Presents paginated account records and exact-selector account details."]

use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_storage_sqlite::api::catalogue::AccountCursor;
use serde_json::json;

use crate::{
    args::chart::{GetAccountArgs, ListAccountsArgs},
    storage::{CliResult, Output, output, page_limit, record_output},
};

pub(super) fn list(args: &ListAccountsArgs) -> CliResult<Output> {
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let page = read.accounts(
        args.cursor
            .as_deref()
            .map(serde_json::from_str::<AccountCursor>)
            .transpose()?
            .as_ref(),
        page_limit(args.limit)?,
    )?;
    let rows = page
        .items
        .iter()
        .map(|record| {
            let definition = &record.definition;
            vec![
                definition.key.clone(),
                definition.label.clone(),
                definition.id.to_string(),
                definition
                    .parent_id
                    .map_or_else(String::new, |id| id.to_string()),
                definition.kind.to_chart().as_str().to_owned(),
                definition.description.clone().unwrap_or_default(),
            ]
        })
        .collect::<Vec<_>>();
    let mut message = crate::table::render(
        &["KEY", "LABEL", "ID", "PARENT", "KIND", "DESCRIPTION"],
        &rows,
    );
    if let Some(next) = &page.next {
        crate::presentation::push_continuation(&mut message, &serde_json::to_string(next)?);
    }
    output(
        message,
        json!({"schema": "clams.chart-account-list.v1", "accounts": page.items, "next": page.next, "root_revision": read.root_info()?.data_revision}),
    )
}

pub(super) fn get(args: &GetAccountArgs) -> CliResult<Output> {
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let record = read.account_by_selector(&args.account)?;
    let definition = &record.definition;
    record_output(
        format!(
            "Account {} ({})\nKey: {}\nDescription: {}\nParent: {}\nClassification: {}\nNormal balance: {}\nOrigin: {}\nOrder: {}\nRevision: {}",
            definition.label,
            definition.id,
            definition.key,
            serde_json::to_string(&definition.description)?,
            definition
                .parent_id
                .map_or_else(|| "none".to_owned(), |id| id.to_string()),
            definition.kind.to_chart().as_str(),
            definition.normal_balance.to_chart().as_str(),
            serde_json::to_string(&definition.origin)?,
            definition.order,
            record.revision.0,
        ),
        json!({"schema": "clams.chart-account-get.v1", "account": record, "root_revision": read.root_info()?.data_revision}),
    )
}

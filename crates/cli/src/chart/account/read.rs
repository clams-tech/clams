#![doc = "Presents paginated account records and exact-selector account details."]

use clams_ledger::AccountId;
use clams_storage_sqlite::api::catalogue::{AccountCursor, AccountRecord};
use serde_json::json;

use crate::{
    args::chart::{GetAccountArgs, ListAccountsArgs},
    storage::{CliResult, Output, output, page_limit, record_output},
};

pub(super) fn list(args: &ListAccountsArgs) -> CliResult<Output> {
    let cursor: Option<AccountCursor> =
        crate::presentation::decode_optional_cursor(args.cursor.as_deref(), "account")?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let page = read.accounts(cursor.as_ref(), page_limit(args.limit)?)?;
    let rows = page
        .items
        .iter()
        .map(|record| {
            let definition = &record.definition;
            Ok(vec![
                definition.label.clone(),
                definition.key.clone(),
                definition.kind.to_chart().as_str().to_owned(),
                parent_label(&read, &page.items, definition.parent_id)?,
                definition.description.clone().unwrap_or_default(),
                definition.id.to_string(),
            ])
        })
        .collect::<CliResult<Vec<_>>>()?;
    let mut message = crate::table::render(
        &["Account", "Key", "Kind", "Parent", "Description", "ID"],
        &rows,
    );
    let next = crate::presentation::encode_optional_cursor(page.next.as_ref())?;
    if let Some(cursor) = next.as_deref() {
        crate::presentation::push_continuation(&mut message, cursor);
    }
    output(
        message,
        json!({"schema": "clams.chart-account-list.v1", "accounts": page.items, "next": next, "root_revision": read.root_info()?.data_revision}),
    )
}

#[doc = "The label of an account's parent, read from the page when it is there; a top-level account has none."]
fn parent_label(
    read: &clams_engine::EngineRead<'_>,
    page: &[AccountRecord],
    parent: Option<AccountId>,
) -> CliResult<String> {
    let Some(parent) = parent else {
        return Ok(String::new());
    };
    if let Some(record) = page.iter().find(|record| record.definition.id == parent) {
        return Ok(record.definition.label.clone());
    }
    Ok(read
        .account(parent)?
        .map_or_else(|| parent.to_string(), |record| record.definition.label))
}

pub(super) fn get(args: &GetAccountArgs) -> CliResult<Output> {
    let engine = crate::book::open()?;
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

#![doc = "Resolves the shared posting filters of the native balance reports."]

use clams_engine::{Engine, EngineRead};
use clams_reports::account_balances::PostingSelection;

use crate::{
    args::report::PostingFilters, connection::selector::resolve_connection, storage::CliResult,
};

#[doc = "Resolves account, connection and asset selectors to the postings a balance report counts."]
pub(super) fn selection(
    filters: &PostingFilters,
    engine: &Engine,
    read: &EngineRead<'_>,
) -> CliResult<PostingSelection> {
    let account = filters
        .account
        .as_deref()
        .map(|account| {
            read.account_by_selector(account)
                .map(|record| record.definition.id)
        })
        .transpose()?;
    let connection = filters
        .connection
        .as_deref()
        .map(|selector| resolve_connection(engine, selector))
        .transpose()?;
    let asset = filters
        .asset
        .as_deref()
        .map(|asset| crate::asset::lookup(read, asset).map(|record| record.definition.id))
        .transpose()?;
    Ok(PostingSelection::new()
        .with_account(account)
        .with_connection(connection)
        .with_asset(asset))
}

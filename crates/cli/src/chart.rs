#![doc = r" Loads persisted charts and dispatches account reads and edits."]

mod account;

use clams_chart::ChartOfAccounts;
use clams_engine::EngineRead;
use clams_storage_sqlite::api::PageLimit;
use clams_storage_sqlite::api::catalogue::{
    AccountDefinition, AccountRecord, MAX_CATALOGUE_ACCOUNTS,
};

use crate::{
    args::chart::ChartCommand,
    failure::context,
    storage::{CliResult, Output},
};

pub(crate) fn run(command: ChartCommand) -> CliResult<Output> {
    match command {
        ChartCommand::Account(args) => account::run(args.command),
    }
}

#[doc = r" Loads the complete active chart from one committed engine read, within the"]
#[doc = r" catalogue's published account bound."]
pub(crate) fn persisted_chart(read: &EngineRead<'_>) -> CliResult<ChartOfAccounts> {
    let accounts = persisted_accounts(read)?;
    chart_from_accounts(&accounts)
}

#[doc = r" Loads live chart definitions and the referenced definitions supplied by one"]
#[doc = r" already selected generation snapshot."]
pub(crate) fn persisted_chart_with_history(
    read: &EngineRead<'_>,
    historical_definitions: &[AccountDefinition],
) -> CliResult<ChartOfAccounts> {
    let mut definitions = persisted_accounts(read)?
        .into_iter()
        .map(|account| (account.definition.id, account.definition))
        .collect::<std::collections::BTreeMap<_, _>>();
    for definition in historical_definitions {
        definitions
            .entry(definition.id)
            .or_insert_with(|| definition.clone());
    }
    chart_from_definitions(&definitions.into_values().collect::<Vec<_>>())
}

fn chart_from_accounts(accounts: &[AccountRecord]) -> CliResult<ChartOfAccounts> {
    let definitions = accounts
        .iter()
        .map(|account| account.definition.to_chart_account())
        .collect::<Result<Vec<_>, _>>()?;
    ChartOfAccounts::try_new(definitions).map_err(context("persisted chart is invalid"))
}

fn chart_from_definitions(accounts: &[AccountDefinition]) -> CliResult<ChartOfAccounts> {
    let definitions = accounts
        .iter()
        .map(AccountDefinition::to_chart_account)
        .collect::<Result<Vec<_>, _>>()?;
    ChartOfAccounts::try_new(definitions).map_err(context("persisted chart is invalid"))
}

fn persisted_accounts(read: &EngineRead<'_>) -> CliResult<Vec<AccountRecord>> {
    let mut accounts = Vec::new();
    let mut cursor = None;
    loop {
        let page = read.accounts(cursor.as_ref(), PageLimit::default())?;
        if accounts.len().saturating_add(page.items.len()) > MAX_CATALOGUE_ACCOUNTS {
            return Err("persisted chart exceeds its account bound".into());
        }
        accounts.extend(page.items);
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    Ok(accounts)
}

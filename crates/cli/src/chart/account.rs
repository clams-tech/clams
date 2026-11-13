#![doc = "Dispatches account reads and applies custom account, metadata, retirement and unretirement edits."]

mod read;

use clams_engine::{
    AccountLookupError, ChartEdit, ChartEditOutcome, LocalEngine, LocalEngineFactory, NewAccount,
};
use clams_ledger::{AccountId, Uuid};
use clams_storage_sqlite::api::catalogue::{
    AccountChildren, AccountDescriptionEdit, AccountUpdate,
};
use serde_json::json;

use crate::{
    args::chart::{
        AccountCommand, AddAccountArgs, RetireAccountArgs, UnretireAccountArgs, UpdateAccountArgs,
    },
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

const REPROCESS_HINT: &str = "Journals need reprocessing: run `clams-cli journals process`.";

pub(super) fn run(command: AccountCommand) -> CliResult<Output> {
    match command {
        AccountCommand::List(args) => read::list(&args),
        AccountCommand::Get(args) => read::get(&args),
        AccountCommand::Add(args) => add(&args),
        AccountCommand::Update(args) => update(&args),
        AccountCommand::Retire(args) => retire(&args),
        AccountCommand::Unretire(args) => unretire(&args),
    }
}

fn add(args: &AddAccountArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let parent = engine.read()?.account_by_selector(&args.parent)?;
    let id = AccountId::try_from(Uuid::new_v4())?;
    let edit = ChartEdit::Add(NewAccount {
        id,
        key: args.key.clone(),
        label: args.label.clone(),
        description: args.description.clone(),
        normal_balance: args.normal_balance.map(Into::into),
        parent_id: parent.definition.id,
        order: args.order,
    });
    apply(&mut engine, args.dry_run, "add", id, &edit)
}

fn update(args: &UpdateAccountArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let id = engine
        .read()?
        .account_by_selector(&args.account)?
        .definition
        .id;
    let description = if args.clear_description {
        crate::presentation::confirm_removal(
            args.removal,
            &format!("clearing the description of account {id}"),
        )?;
        Some(AccountDescriptionEdit::Clear)
    } else {
        args.description.clone().map(AccountDescriptionEdit::Set)
    };
    let edit = ChartEdit::Update(AccountUpdate {
        id,
        label: args.label.clone(),
        description,
    });
    apply(&mut engine, args.removal.dry_run, "update", id, &edit)
}

fn retire(args: &RetireAccountArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let id = engine
        .read()?
        .account_by_selector(&args.account)?
        .definition
        .id;
    let edit = ChartEdit::Retire {
        id,
        children: if args.reparent_children {
            AccountChildren::ReparentToParent
        } else {
            AccountChildren::Reject
        },
    };
    apply(&mut engine, args.dry_run, "retire", id, &edit)
}

fn unretire(args: &UnretireAccountArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let id = match read.account_by_selector(&args.account) {
        Ok(live) => live.definition.id,
        Err(AccountLookupError::NotFound(_)) => {
            read.retired_account_by_selector(&args.account)?
                .definition
                .id
        }
        Err(error) => return Err(error.into()),
    };
    drop(read);
    apply(
        &mut engine,
        args.dry_run,
        "unretire",
        id,
        &ChartEdit::Unretire { id },
    )
}

fn apply(
    engine: &mut LocalEngine,
    dry_run: bool,
    operation: &str,
    id: AccountId,
    edit: &ChartEdit,
) -> CliResult<Output> {
    if dry_run {
        engine.preview_chart_edit(edit)?;
        return record_output(
            format!("Dry run: chart {operation} of account {id} is valid; nothing was written."),
            WriteStatus::DryRun { would_change: true }
                .with(json!({ "schema": schema(operation), "operation": operation, "account_id": id.to_string() })),
        );
    }
    let outcome = engine.edit_chart(edit)?;
    applied(operation, id, &outcome)
}

#[doc = r" The versioned JSON schema name of a `chart account OPERATION` result."]
fn schema(operation: &str) -> String {
    format!("clams.chart-account-{operation}.v1")
}

fn applied(operation: &str, id: AccountId, outcome: &ChartEditOutcome) -> CliResult<Output> {
    let mut message = format!("Chart {operation} of account {id} committed.");
    if outcome.journals_need_reprocessing {
        message.push('\n');
        message.push_str(REPROCESS_HINT);
    }
    record_output(
        message,
        WriteStatus::Applied.with(json!({
            "schema": schema(operation),
            "operation": operation,
            "account_id": id.to_string(),
            "key": outcome.account.as_ref().map(|record| record.definition.key.as_str()),
            "label": outcome.account.as_ref().map(|record| record.definition.label.as_str()),
            "description": outcome.account.as_ref().and_then(|record| record.definition.description.as_deref()),
            "revision": outcome.account.as_ref().map(|record| record.revision.0),
            "journals_need_reprocessing": outcome.journals_need_reprocessing,
            "root_revision": outcome.revision,
        })),
    )
}

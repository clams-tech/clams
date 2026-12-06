#![doc = "Dispatches account reads and applies custom account, metadata, retirement and unretirement edits."]

mod read;

use clams_engine::api::catalogue::{AccountChildren, AccountDescriptionEdit, AccountUpdate};
use clams_engine::{AccountLookupError, ChartEdit, ChartEditOutcome, Engine, NewAccount};
use clams_ledger::AccountId;
use serde_json::json;

use crate::{
    args::chart::{
        AddAccountArgs, ChartCommand, RetireAccountArgs, UnretireAccountArgs, UpdateAccountArgs,
    },
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

const REPROCESS_HINT: &str = "Journals need reprocessing: run `clams journals process`.";

pub(super) fn run(command: ChartCommand) -> CliResult<Output> {
    match command {
        ChartCommand::List(args) => read::list(&args),
        ChartCommand::Get(args) => read::get(&args),
        ChartCommand::Add(args) => add(&args),
        ChartCommand::Update(args) => update(&args),
        ChartCommand::Retire(args) => retire(&args),
        ChartCommand::Unretire(args) => unretire(&args),
    }
}

fn add(args: &AddAccountArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let parent = engine.read()?.account_by_selector(&args.parent)?;
    let key = match &args.key {
        Some(key) => key.clone(),
        None => derive_account_key(&parent.definition.key, &args.label)?,
    };
    let id = AccountId::try_from(uuid::Uuid::new_v4().into_bytes())?;
    let edit = ChartEdit::Add(
        NewAccount::new(
            id,
            key,
            args.label.clone(),
            parent.definition.id,
            args.order,
        )
        .with_description(args.description.clone())
        .with_normal_balance(args.normal_balance.map(Into::into)),
    );
    apply(&mut engine, args.dry_run, "add", id, &edit)
}

fn derive_account_key(parent_key: &str, label: &str) -> CliResult<String> {
    let mut slug = String::new();
    let mut prev_sep = false;
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !slug.is_empty() && !prev_sep {
            slug.push('_');
            prev_sep = true;
        }
    }
    let trimmed = slug.trim_end_matches('_');
    if trimmed.is_empty() {
        return Err(
            "could not derive an ASCII semantic key from --label; pass --key explicitly".into(),
        );
    }
    Ok(format!("{parent_key}.{trimmed}"))
}

fn update(args: &UpdateAccountArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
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
    let mut engine = crate::book::open()?;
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
    let mut engine = crate::book::open()?;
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
    engine: &mut Engine,
    dry_run: bool,
    operation: &str,
    id: AccountId,
    edit: &ChartEdit,
) -> CliResult<Output> {
    if dry_run {
        engine.preview_chart_edit(edit)?;
        let would_change = chart_edit_would_change(engine, edit)?;
        return record_output(
            format!("Dry run: chart {operation} of account {id} is valid; nothing was written."),
            WriteStatus::DryRun { would_change }
                .with(json!({ "schema": schema(operation), "operation": operation, "account_id": id.to_string() })),
        );
    }
    let outcome = engine.edit_chart(edit)?;
    applied(operation, id, &outcome)
}

fn chart_edit_would_change(engine: &Engine, edit: &ChartEdit) -> CliResult<bool> {
    let ChartEdit::Update(update) = edit else {
        return Ok(true);
    };
    let read = engine.read()?;
    let Some(stored) = read.account(update.id)? else {
        return Ok(true);
    };
    let label_changes = update
        .label
        .as_deref()
        .is_some_and(|label| label != stored.definition.label);
    let description_changes = match &update.description {
        Some(AccountDescriptionEdit::Set(text)) => {
            stored.definition.description.as_deref() != Some(text.as_str())
        }
        Some(AccountDescriptionEdit::Clear) => stored.definition.description.is_some(),
        Some(_) => true,
        None => false,
    };
    Ok(label_changes || description_changes)
}

#[doc = r" The versioned JSON schema name of a `chart OPERATION` result."]
fn schema(operation: &str) -> String {
    format!("clams.chart-{operation}.v1")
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
            "next_command": outcome.journals_need_reprocessing.then_some("clams journals process"),
        })),
    )
}

#![doc = "Resolves account selectors and submits atomic event-level third-party custody edits."]

use clams_chart::{AssetAccount, LiabilityAccount, StandardAccount};
use clams_engine::{EventAnnotationEdit, LocalEngine};
use clams_ledger::AccountId;
use clams_source::EventId;
use clams_storage_sqlite::api::event_metadata::{EventCustody, EventNote, EventTag};

use super::edit::{apply_edits, write_mode};
use crate::args::metadata::custody::{ClearCustodyArgs, CustodyCommand, SetCustodyArgs};
use crate::storage::{CliResult, Output};

pub(super) fn run(command: CustodyCommand) -> CliResult<Output> {
    match command {
        CustodyCommand::Set(args) => set(&args),
        CustodyCommand::Clear(args) => clear(&args),
    }
}

fn set(args: &SetCustodyArgs) -> CliResult<Output> {
    let event_id = EventId::new(&args.event_id)?;
    let note = args.note.as_deref().map(EventNote::parse).transpose()?;
    let tags = args
        .tags
        .iter()
        .map(|text| EventTag::parse(text))
        .collect::<Result<Vec<_>, _>>()?;
    let mut engine = crate::book::open()?;
    let asset_account = resolve_account(
        &engine,
        args.asset.as_deref(),
        StandardAccount::Asset(AssetAccount::ThirdPartyCustody).id(),
    )?;
    let liability_account = resolve_account(
        &engine,
        args.liability.as_deref(),
        StandardAccount::Liability(LiabilityAccount::FundsHeldForOthers).id(),
    )?;
    let mut edits = vec![EventAnnotationEdit::SetCustody(EventCustody {
        asset_account,
        liability_account,
        fee_payer: args.fee_payer.into(),
    })];
    if let Some(note) = note {
        edits.push(EventAnnotationEdit::SetNote(note));
    }
    for tag in tags {
        edits.push(EventAnnotationEdit::AddTag(tag));
    }
    apply_edits(
        &mut engine,
        &event_id,
        edits,
        write_mode(args.dry_run),
        "clams.metadata-custody-set.v1",
    )
}

fn clear(args: &ClearCustodyArgs) -> CliResult<Output> {
    let event_id = EventId::new(&args.event_id)?;
    crate::presentation::confirm_removal(
        args.removal,
        &format!("clearing third-party custody on event {event_id}"),
    )?;
    let mut engine = crate::book::open()?;
    apply_edits(
        &mut engine,
        &event_id,
        vec![EventAnnotationEdit::ClearCustody],
        write_mode(args.removal.dry_run),
        "clams.metadata-custody-clear.v1",
    )
}

fn resolve_account(
    engine: &LocalEngine,
    selector: Option<&str>,
    default_id: AccountId,
) -> CliResult<AccountId> {
    let Some(selector) = selector else {
        return Ok(default_id);
    };
    Ok(engine.read()?.account_by_selector(selector)?.definition.id)
}

#![doc = "Sets and clears event metadata fields atomically and formats applied or previewed outcomes."]

use clams_engine::api::event_metadata::{
    EventBtcFiatOverride, EventNote, EventTag, EventTaxTreatment,
};
use clams_engine::{
    Engine, EngineRead, EventAnnotationBatchRequest, EventAnnotationEdit, EventAnnotationOutcome,
};
use clams_ledger::{Decimal, JournalId, LineId};
use clams_rates::{CurrencyPair, FiatCode, parse_price};
use clams_source::EventId;
use serde_json::{Map, Value, json};

use super::present::{metadata_json, summary_text};
use crate::args::metadata::edit::{ClearArgs, SetArgs, TreatmentKindArg};
use crate::storage::{CliResult, Output, record_output};
use crate::write_status::WriteStatus;

#[derive(Clone, Copy)]
pub(super) enum WriteMode {
    Apply,
    Preview,
}

pub(super) const fn write_mode(dry_run: bool) -> WriteMode {
    if dry_run {
        WriteMode::Preview
    } else {
        WriteMode::Apply
    }
}

pub(super) fn set(args: &SetArgs) -> CliResult<Output> {
    let explicit_fiat = args.fiat.as_deref().map(FiatCode::parse).transpose()?;
    if explicit_fiat.is_some()
        && args.rate.is_none()
        && !matches!(args.treatment, Some(TreatmentKindArg::CarryoverBasis))
    {
        return Err("--fiat applies only with --rate or --treatment carryover-basis".into());
    }
    let Some(raw_id) = args.event_id.as_deref() else {
        if !args.filters.any_active() {
            return Err(
                "supply an event/journal ID or at least one bulk filter (--connection, --account, --kind, --from, --to, --search, --match-tag, ...)"
                    .into(),
            );
        }
        let mut engine = crate::book::open()?;
        let edits = build_set_edits(&engine.read()?, args, explicit_fiat.as_ref())?;
        return super::bulk::run(&mut engine, args, &edits);
    };
    let mut engine = crate::book::open()?;
    let connection = args
        .filters
        .connection
        .as_deref()
        .map(|selector| crate::connection::selector::resolve_connection(&engine, selector))
        .transpose()?;
    let (event_id, edits) = {
        let read = engine.read()?;
        let event_id = super::resolve::event_id_with_connection(&read, raw_id, connection)?;
        let edits = build_set_edits(&read, args, explicit_fiat.as_ref())?;
        (event_id, edits)
    };
    apply_edits(
        &mut engine,
        &event_id,
        edits,
        write_mode(args.dry_run),
        "clams.metadata-set.v1",
    )
}

pub(super) fn clear(args: &ClearArgs) -> CliResult<Output> {
    let raw = EventId::new(&args.event_id)?;
    let (edits, description) = build_clear_edits(args)?;
    crate::presentation::confirm_removal(
        args.removal,
        &format!("clearing {description} on event {raw}"),
    )?;
    let mut engine = crate::book::open()?;
    let event_id = super::resolve::event_id(&engine.read()?, raw.as_str())?;
    apply_edits(
        &mut engine,
        &event_id,
        edits,
        write_mode(args.removal.dry_run),
        "clams.metadata-clear.v1",
    )
}

pub(super) fn apply_edits(
    engine: &mut Engine,
    event_id: &EventId,
    edits: Vec<EventAnnotationEdit>,
    mode: WriteMode,
    schema: &str,
) -> CliResult<Output> {
    apply_edits_with_warnings(engine, event_id, edits, mode, schema, &[])
}

pub(super) fn apply_edits_with_warnings(
    engine: &mut Engine,
    event_id: &EventId,
    edits: Vec<EventAnnotationEdit>,
    mode: WriteMode,
    schema: &str,
    warnings: &[String],
) -> CliResult<Output> {
    let request = EventAnnotationBatchRequest::new(event_id.clone(), edits);
    let (status, metadata) = match mode {
        WriteMode::Preview => {
            let plan = engine.read()?.plan_event_annotations(&request)?;
            (
                WriteStatus::DryRun {
                    would_change: plan.changed,
                },
                plan.metadata,
            )
        }
        WriteMode::Apply => match engine.edit_event_annotations(&request)? {
            EventAnnotationOutcome::Applied { metadata, .. } => (WriteStatus::Applied, metadata),
            EventAnnotationOutcome::Unchanged { metadata } => (WriteStatus::Unchanged, metadata),
            _ => return Err("unsupported event annotation outcome".into()),
        },
    };
    let journals_need_reprocessing = matches!(
        engine.read()?.fresh_generation(),
        Err(clams_engine::ProjectionError::Generation(
            clams_engine::JournalGenerationError::Stale
        ))
    );
    let next_command = (journals_need_reprocessing && matches!(status, WriteStatus::Applied))
        .then_some("clams journals process");
    let mut value = Map::from_iter([
        ("schema".to_owned(), json!(schema)),
        (
            "journals_need_reprocessing".to_owned(),
            json!(journals_need_reprocessing),
        ),
        ("next_command".to_owned(), json!(next_command)),
    ]);
    if !warnings.is_empty() {
        value.insert("warnings".to_owned(), json!(warnings));
    }
    value.extend(metadata_json(&metadata));
    let action = match mode {
        WriteMode::Preview => format!("dry run (proposed revision {})", metadata.revision.0),
        WriteMode::Apply => format!("{} (revision {})", status.as_str(), metadata.revision.0),
    };
    let mut text = format!(
        "Event {}: {action}; {}",
        metadata.event_id,
        summary_text(&metadata)
    );
    for warning in warnings {
        text.push_str("\nWarning: ");
        text.push_str(warning);
    }
    record_output(text, status.with(Value::Object(value)))
}

fn build_set_edits(
    read: &EngineRead<'_>,
    args: &SetArgs,
    explicit_fiat: Option<&FiatCode>,
) -> CliResult<Vec<EventAnnotationEdit>> {
    let mut edits = Vec::new();
    if let Some(text) = &args.note {
        edits.push(EventAnnotationEdit::SetNote(EventNote::parse(text)?));
    }
    for tag in &args.tags {
        edits.push(EventAnnotationEdit::AddTag(EventTag::parse(tag)?));
    }
    for tag in &args.remove_tags {
        edits.push(EventAnnotationEdit::RemoveTag(EventTag::parse(tag)?));
    }
    if args.exclude {
        edits.push(EventAnnotationEdit::SetExcluded(true));
    } else if args.include {
        edits.push(EventAnnotationEdit::SetExcluded(false));
    }
    if let Some(rate_text) = &args.rate {
        let rate = Decimal::from_str_exact(&parse_price(rate_text)?.to_string())?;
        let fiat = resolve_fiat(read, explicit_fiat)?;
        edits.push(EventAnnotationEdit::SetBtcFiatRate(EventBtcFiatOverride {
            pair: CurrencyPair::btc_to(fiat).to_string(),
            rate,
        }));
    }
    if let Some(kind) = args.treatment {
        let treatment = build_treatment(read, kind, args, explicit_fiat)?;
        edits.push(EventAnnotationEdit::SetTaxTreatment(treatment));
    }
    Ok(edits)
}

fn build_clear_edits(args: &ClearArgs) -> CliResult<(Vec<EventAnnotationEdit>, String)> {
    if args.all {
        return Ok((
            vec![EventAnnotationEdit::ClearAll],
            "all metadata".to_owned(),
        ));
    }
    let mut edits = Vec::new();
    let mut labels = Vec::new();
    if args.annotations.note {
        edits.push(EventAnnotationEdit::ClearNote);
        labels.push("note");
    }
    for tag in &args.tags {
        edits.push(EventAnnotationEdit::RemoveTag(EventTag::parse(tag)?));
    }
    if !args.tags.is_empty() {
        labels.push("tag(s)");
    }
    if args.annotations.exclude {
        edits.push(EventAnnotationEdit::SetExcluded(false));
        labels.push("exclusion");
    }
    if args.annotations.rate {
        edits.push(EventAnnotationEdit::ClearBtcFiatRate);
        labels.push("manual rate");
    }
    if args.classifications.treatment {
        edits.push(EventAnnotationEdit::ClearTaxTreatment);
        labels.push("tax treatment");
    }
    if args.classifications.custody {
        edits.push(EventAnnotationEdit::ClearCustody);
        labels.push("third-party custody");
    }
    if args.classifications.all_accounts {
        edits.push(EventAnnotationEdit::ClearAllAccounts);
        labels.push("all account remaps");
    } else if !args.accounts.is_empty() {
        for spec in &args.accounts {
            let (journal_id, line_id) = parse_account_spec(spec)?;
            edits.push(EventAnnotationEdit::ClearAccount {
                journal_id,
                line_id,
            });
        }
        labels.push("account remap(s)");
    }
    Ok((edits, labels.join(", ")))
}

fn parse_account_spec(spec: &str) -> CliResult<(JournalId, LineId)> {
    let Some((journal, line)) = spec.rsplit_once('=') else {
        return Err(format!("--account `{spec}` must be formatted as JOURNAL_ID=LINE_ID").into());
    };
    Ok((JournalId::new(journal)?, LineId::new(line)?))
}

fn resolve_fiat(read: &EngineRead<'_>, explicit: Option<&FiatCode>) -> CliResult<FiatCode> {
    match explicit {
        Some(code) => Ok(code.clone()),
        None => crate::setup::reporting_fiat(read, None),
    }
}

fn build_treatment(
    read: &EngineRead<'_>,
    kind: TreatmentKindArg,
    args: &SetArgs,
    explicit_fiat: Option<&FiatCode>,
) -> CliResult<EventTaxTreatment> {
    let has_carryover_flags =
        args.basis.is_some() || args.acquired_at.is_some() || args.loss_basis.is_some();
    match kind {
        TreatmentKindArg::NonRealization => {
            if has_carryover_flags {
                return Err(
                    "--basis, --acquired-at and --loss-basis apply only to --treatment carryover-basis"
                        .into(),
                );
            }
            Ok(EventTaxTreatment::NonRealization)
        }
        TreatmentKindArg::WriteOff => {
            if has_carryover_flags {
                return Err(
                    "--basis, --acquired-at and --loss-basis apply only to --treatment carryover-basis"
                        .into(),
                );
            }
            Ok(EventTaxTreatment::WriteOff)
        }
        TreatmentKindArg::CarryoverBasis => {
            let basis = parse_non_negative_decimal(
                "--basis",
                args.basis
                    .as_deref()
                    .ok_or("--treatment carryover-basis requires --basis AMOUNT")?,
            )?;
            let fiat = resolve_fiat(read, explicit_fiat)?;
            let pair = CurrencyPair::btc_to(fiat).to_string();
            let acquired_text = args
                .acquired_at
                .as_deref()
                .ok_or("--treatment carryover-basis requires --acquired-at RFC3339")?;
            let acquired_at =
                crate::report::journal_entries::parse_bound("--acquired-at", Some(acquired_text))?
                    .ok_or("--acquired-at requires an RFC 3339 timestamp")?;
            let loss_basis = args
                .loss_basis
                .as_deref()
                .map(|text| parse_non_negative_decimal("--loss-basis", text))
                .transpose()?;
            Ok(EventTaxTreatment::CarryoverBasis {
                basis,
                pair,
                acquired_at,
                loss_basis,
            })
        }
    }
}

fn parse_non_negative_decimal(flag: &str, text: &str) -> CliResult<Decimal> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.contains(['e', 'E', '+', '-', '_']) {
        return Err(format!("{flag} must be a non-negative plain decimal, got {text}").into());
    }
    let value = trimmed
        .parse::<Decimal>()
        .map_err(|error| format!("{flag} is not a valid decimal: {error}"))?;
    if value.is_sign_negative() {
        return Err(format!("{flag} must be non-negative").into());
    }
    Ok(value)
}

#![doc = r" Source-event decisions (tags, notes, exclusion, manual rate) and structured presentation of proposed or committed records."]

use clams_engine::{
    EventAnnotationEdit, EventAnnotationOutcome, EventAnnotationRequest, LocalEngine,
};
use clams_ledger::Decimal;
use clams_rates::{CurrencyPair, FiatCode, parse_price};
use clams_source::EventId;
use clams_storage_sqlite::api::event_metadata::{
    EventBtcFiatOverride, EventMetadata, EventNote, EventTag, EventTaxTreatment,
};
use serde_json::json;

use crate::{
    args::event::{
        EventCommand, EventNoteCommand, EventRateCommand, EventRemovalArgs, EventTagCommand,
        EventTargetArgs, EventTreatmentCommand, SetTreatmentArgs, TreatmentKindArg,
    },
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

pub(crate) fn run(command: EventCommand) -> CliResult<Output> {
    let planned = match command {
        EventCommand::Tag(args) => match args.command {
            EventTagCommand::Add(args) => Planned::additive(
                &args.target,
                EventAnnotationEdit::AddTag(EventTag::parse(&args.tag)?),
                "clams.event-tag-add.v1",
            )?,
            EventTagCommand::Clear(args) => {
                let tag = EventTag::parse(&args.tag)?;
                let action = format!("clearing tag {tag}");
                Planned::removal(
                    &args.target,
                    EventAnnotationEdit::RemoveTag(tag),
                    "clams.event-tag-clear.v1",
                    &action,
                )?
            }
        },
        EventCommand::Note(args) => match args.command {
            EventNoteCommand::Set(args) => Planned::additive(
                &args.target,
                EventAnnotationEdit::SetNote(EventNote::parse(&args.text)?),
                "clams.event-note-set.v1",
            )?,
            EventNoteCommand::Clear(target) => Planned::removal(
                &target,
                EventAnnotationEdit::ClearNote,
                "clams.event-note-clear.v1",
                "clearing the note",
            )?,
        },
        EventCommand::Exclude(target) => Planned::additive(
            &target,
            EventAnnotationEdit::SetExcluded(true),
            "clams.event-exclude.v1",
        )?,
        EventCommand::Include(target) => Planned::additive(
            &target,
            EventAnnotationEdit::SetExcluded(false),
            "clams.event-include.v1",
        )?,
        EventCommand::Rate(args) => match args.command {
            EventRateCommand::Set(args) => {
                let event_id = EventId::new(&args.target.event_id)?;
                let rate = parse_price(&args.rate)?;
                let explicit = args.fiat.as_deref().map(FiatCode::parse).transpose()?;
                let mut engine = crate::book::open()?;
                let fiat = match explicit {
                    Some(code) => code,
                    None => crate::setup::reporting_fiat(&engine.read()?, None)?,
                };
                return apply(
                    &mut engine,
                    &event_id,
                    EventAnnotationEdit::SetBtcFiatRate(EventBtcFiatOverride {
                        pair: CurrencyPair::btc_to(fiat).to_string(),
                        rate,
                    }),
                    write_mode(args.target.dry_run),
                    "clams.event-rate-set.v1",
                );
            }
            EventRateCommand::Clear(target) => Planned::removal(
                &target,
                EventAnnotationEdit::ClearBtcFiatRate,
                "clams.event-rate-clear.v1",
                "clearing the manual rate",
            )?,
        },
        EventCommand::Treatment(args) => match args.command {
            EventTreatmentCommand::Set(args) => {
                let event_id = EventId::new(&args.target.event_id)?;
                let explicit_fiat = args.fiat.as_deref().map(FiatCode::parse).transpose()?;
                let mut engine = crate::book::open()?;
                let treatment = build_treatment(&engine.read()?, &args, explicit_fiat)?;
                return apply(
                    &mut engine,
                    &event_id,
                    EventAnnotationEdit::SetTaxTreatment(treatment),
                    write_mode(args.target.dry_run),
                    "clams.event-treatment-set.v1",
                );
            }
            EventTreatmentCommand::Clear(target) => Planned::removal(
                &target,
                EventAnnotationEdit::ClearTaxTreatment,
                "clams.event-treatment-clear.v1",
                "clearing the tax treatment override",
            )?,
        },
    };
    let mut engine = crate::book::open()?;
    apply(
        &mut engine,
        &planned.event_id,
        planned.edit,
        write_mode(planned.dry_run),
        planned.schema,
    )
}

#[doc = "One validated event edit, confirmed when it removes data."]
struct Planned {
    event_id: EventId,
    dry_run: bool,
    edit: EventAnnotationEdit,
    schema: &'static str,
}

impl Planned {
    fn additive(
        target: &EventTargetArgs,
        edit: EventAnnotationEdit,
        schema: &'static str,
    ) -> CliResult<Self> {
        Ok(Self {
            event_id: EventId::new(&target.event_id)?,
            dry_run: target.dry_run,
            edit,
            schema,
        })
    }

    fn removal(
        target: &EventRemovalArgs,
        edit: EventAnnotationEdit,
        schema: &'static str,
        action: &str,
    ) -> CliResult<Self> {
        let event_id = EventId::new(&target.event_id)?;
        crate::presentation::confirm_removal(
            target.removal,
            &format!("{action} on event {event_id}"),
        )?;
        Ok(Self {
            event_id,
            dry_run: target.removal.dry_run,
            edit,
            schema,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum WriteMode {
    Apply,
    Preview,
}

pub(crate) fn write_mode(dry_run: bool) -> WriteMode {
    if dry_run {
        WriteMode::Preview
    } else {
        WriteMode::Apply
    }
}

#[doc = r" Applies or previews one annotation edit and reports the record under the command's `schema`."]
pub(crate) fn apply(
    engine: &mut LocalEngine,
    event_id: &EventId,
    edit: EventAnnotationEdit,
    mode: WriteMode,
    schema: &str,
) -> CliResult<Output> {
    let request = EventAnnotationRequest {
        event_id: event_id.clone(),
        edit,
    };
    let (status, metadata) = match mode {
        WriteMode::Preview => {
            let plan = engine.read()?.plan_event_annotation(&request)?;
            (
                WriteStatus::DryRun {
                    would_change: plan.changed,
                },
                plan.metadata,
            )
        }
        WriteMode::Apply => match engine.edit_event_annotation(&request)? {
            EventAnnotationOutcome::Applied { metadata, .. } => (WriteStatus::Applied, metadata),
            EventAnnotationOutcome::Unchanged { metadata } => (WriteStatus::Unchanged, metadata),
        },
    };
    let mut value = serde_json::Map::from_iter([("schema".to_owned(), json!(schema))]);
    value.extend(metadata_json(&metadata));
    let action = match mode {
        WriteMode::Preview => format!("dry run (proposed revision {})", metadata.revision.0),
        WriteMode::Apply => format!("{} (revision {})", status.as_str(), metadata.revision.0),
    };
    record_output(
        format!(
            "Event {}: {action}; tags: [{}]; note: {}",
            metadata.event_id,
            metadata.tags.join(", "),
            metadata.note.as_deref().unwrap_or("none"),
        ),
        status.with(serde_json::Value::Object(value)),
    )
}

#[doc = r" JSON form of one stored annotation record."]
pub(crate) fn metadata_json(
    metadata: &EventMetadata,
) -> serde_json::Map<String, serde_json::Value> {
    serde_json::Map::from_iter([
        ("event_id".to_owned(), json!(metadata.event_id.as_str())),
        ("revision".to_owned(), json!(metadata.revision.0)),
        ("tags".to_owned(), json!(metadata.tags)),
        ("note".to_owned(), json!(metadata.note)),
        ("excluded".to_owned(), json!(metadata.excluded)),
        (
            "btc_fiat_override".to_owned(),
            rate_override_json(metadata.btc_fiat_override.as_ref()),
        ),
        (
            "tax_treatment".to_owned(),
            tax_treatment_json(metadata.tax_treatment.as_ref()),
        ),
        (
            "account_adjustments".to_owned(),
            json!(metadata.account_adjustments.iter().map(|adjustment| json!({
                "journal_id": adjustment.journal_id.as_str(), "line_id": adjustment.line_id.as_str(),
                "account_id": adjustment.account_id.to_string(), "changed_at": adjustment.changed_at.to_rfc3339(),
            })).collect::<Vec<_>>()),
        ),
    ])
}

fn build_treatment(
    read: &clams_engine::EngineRead<'_>,
    args: &SetTreatmentArgs,
    explicit_fiat: Option<FiatCode>,
) -> CliResult<EventTaxTreatment> {
    let has_carryover_flags = args.basis.is_some()
        || args.fiat.is_some()
        || args.acquired_at.is_some()
        || args.loss_basis.is_some();
    match args.kind {
        TreatmentKindArg::NonRealization => {
            if has_carryover_flags {
                return Err(
                    "--basis, --fiat, --acquired-at and --loss-basis apply only to --kind carryover-basis"
                        .into(),
                );
            }
            Ok(EventTaxTreatment::NonRealization)
        }
        TreatmentKindArg::WriteOff => {
            if has_carryover_flags {
                return Err(
                    "--basis, --fiat, --acquired-at and --loss-basis apply only to --kind carryover-basis"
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
                    .ok_or("--kind carryover-basis requires --basis AMOUNT")?,
            )?;
            let fiat = match explicit_fiat {
                Some(code) => code,
                None => crate::setup::reporting_fiat(read, None)?,
            };
            let pair = CurrencyPair::btc_to(fiat).to_string();
            let acquired_text = args
                .acquired_at
                .as_deref()
                .ok_or("--kind carryover-basis requires --acquired-at RFC3339")?;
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

fn tax_treatment_json(value: Option<&EventTaxTreatment>) -> serde_json::Value {
    match value {
        None => serde_json::Value::Null,
        Some(EventTaxTreatment::NonRealization) => json!({"kind": "non_realization"}),
        Some(EventTaxTreatment::WriteOff) => json!({"kind": "write_off"}),
        Some(EventTaxTreatment::CarryoverBasis {
            basis,
            pair,
            acquired_at,
            loss_basis,
        }) => json!({
            "kind": "carryover_basis",
            "basis": basis.to_string(),
            "pair": pair,
            "acquired_at": acquired_at.to_rfc3339(),
            "loss_basis": loss_basis.map(|amount| amount.to_string()),
        }),
    }
}

#[doc = "Presents an optional manual rate with its exact decimal price as text."]
fn rate_override_json(value: Option<&EventBtcFiatOverride>) -> serde_json::Value {
    value.map_or(
        serde_json::Value::Null,
        |value| json!({"pair": value.pair, "rate": value.rate.to_string()}),
    )
}

#![doc = "Saves, lists and removes lot designations and presents them."]

mod cutover;

use clams_engine::api::lot_designations::{DesignatedLot, DesignationLeg, LotDesignation};
use clams_engine::{LotDesignationHealth, LotDesignationStatus, WriteMode};
use clams_ledger::Amount;
use serde_json::{Value, json};

use crate::{
    args::designation::{DesignationCommand, LegArg, SetDesignationArgs},
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

pub(crate) fn run(command: DesignationCommand) -> CliResult<Output> {
    match command {
        DesignationCommand::Set(args) => set(&args),
        DesignationCommand::List(_) => list(),
        DesignationCommand::Cutover(args) => cutover::run(args.command),
        DesignationCommand::Delete(args) => {
            let leg = leg(args.leg);
            crate::presentation::confirm_removal(
                args.removal,
                &format!(
                    "deleting the {} designation of disposal {}",
                    leg.as_str(),
                    args.disposal_lot_id
                ),
            )?;
            let mut engine = crate::book::open()?;
            let removed = engine.delete_lot_designation(
                &args.disposal_lot_id,
                leg,
                write_mode(args.removal.dry_run),
            )?;
            let status = status(args.removal.dry_run, removed.is_some());
            let message = format!(
                "Designation of disposal {} {}: {}",
                args.disposal_lot_id,
                leg.as_str(),
                status.as_str()
            );
            record_output(
                message,
                status.with(json!({
                    "schema": "clams.designation-delete.v1",
                    "disposal_lot_id": args.disposal_lot_id,
                    "leg": leg.as_str(),
                    "removed": removed.as_ref().map(designation_json),
                })),
            )
        }
    }
}

const fn leg(leg: LegArg) -> DesignationLeg {
    match leg {
        LegArg::Principal => DesignationLeg::Principal,
        LegArg::Fee => DesignationLeg::Fee,
    }
}

const fn write_mode(dry_run: bool) -> WriteMode {
    if dry_run {
        WriteMode::DryRun
    } else {
        WriteMode::Apply
    }
}

const fn status(dry_run: bool, changed: bool) -> WriteStatus {
    if dry_run {
        WriteStatus::DryRun {
            would_change: changed,
        }
    } else {
        WriteStatus::committed(changed)
    }
}

fn lot(text: &str) -> CliResult<DesignatedLot> {
    let invalid = || {
        format!(
            "--lot {text} must be ACQUISITION_LOT_ID=SATS with a positive satoshi quantity of up to three decimals"
        )
    };
    let (id, quantity) = text.rsplit_once('=').ok_or_else(invalid)?;
    let amount = Amount::parse(quantity, 3).map_err(|error| format!("{}: {error}", invalid()))?;
    Ok(DesignatedLot {
        acquisition_lot_id: id.to_owned(),
        quantity: amount,
    })
}

fn set(args: &SetDesignationArgs) -> CliResult<Output> {
    let designation = LotDesignation {
        disposal_lot_id: args.disposal_lot_id.clone(),
        leg: leg(args.leg),
        lots: args
            .lots
            .iter()
            .map(|text| lot(text))
            .collect::<CliResult<Vec<_>>>()?,
        designated_at: crate::display::now_timestamp(),
    };
    let mut engine = crate::book::open()?;
    let replaced = engine.set_lot_designation(&designation, write_mode(args.dry_run))?;
    let status = status(args.dry_run, replaced.as_ref() != Some(&designation));
    let message = format!(
        "Designation of disposal {} {}: {}",
        designation.disposal_lot_id,
        designation.leg.as_str(),
        status.as_str()
    );
    record_output(
        message,
        status.with(json!({
            "schema": "clams.designation-set.v1",
            "designation": designation_json(&designation),
            "replaced": replaced.as_ref().map(designation_json),
        })),
    )
}

fn list() -> CliResult<Output> {
    let engine = crate::book::open()?;
    let statuses = engine.read()?.lot_designation_statuses()?;
    let lines = statuses
        .iter()
        .map(designation_status_line)
        .collect::<Vec<_>>();
    let message = if lines.is_empty() {
        "No lot designations are saved".to_owned()
    } else {
        lines.join("\n")
    };
    record_output(
        message,
        json!({
            "schema": "clams.designation-list.v1",
            "items": statuses.iter().map(designation_status_json).collect::<Vec<_>>(),
        }),
    )
}

fn designation_status_line(item: &LotDesignationStatus) -> String {
    let designation = &item.designation;
    let status = match &item.health {
        LotDesignationHealth::Active => "active".to_owned(),
        LotDesignationHealth::Unchecked => "unchecked (no published journals)".to_owned(),
        LotDesignationHealth::Orphaned {
            missing_disposal,
            missing_acquisitions,
        } => {
            let mut reasons = Vec::new();
            if *missing_disposal {
                reasons.push("disposal missing".to_owned());
            }
            if !missing_acquisitions.is_empty() {
                reasons.push(format!(
                    "{} acquisition lot(s) missing",
                    missing_acquisitions.len()
                ));
            }
            format!("orphaned: {}", reasons.join(", "))
        }
        _ => "unknown".to_owned(),
    };
    format!(
        "[{}] {} {}: {} (designated {})",
        status,
        designation.disposal_lot_id,
        designation.leg.as_str(),
        lots_text(&designation.lots),
        designation.designated_at.to_rfc3339()
    )
}

fn designation_status_json(item: &LotDesignationStatus) -> Value {
    let designation = &item.designation;
    let (status, missing_disposal, missing_acquisitions) = match &item.health {
        LotDesignationHealth::Active => ("active", false, Vec::new()),
        LotDesignationHealth::Unchecked => ("unchecked", false, Vec::new()),
        LotDesignationHealth::Orphaned {
            missing_disposal,
            missing_acquisitions,
        } => ("orphaned", *missing_disposal, missing_acquisitions.clone()),
        _ => ("unknown", false, Vec::new()),
    };
    json!({
        "disposal_lot_id": designation.disposal_lot_id,
        "leg": designation.leg.as_str(),
        "designated_at": designation.designated_at.to_rfc3339(),
        "lots": lots_json(&designation.lots),
        "status": status,
        "missing_disposal": missing_disposal,
        "missing_acquisitions": missing_acquisitions,
    })
}

fn sats(lot: &DesignatedLot) -> String {
    lot.quantity.to_string()
}

#[doc = "Designated lots as `ID=SATS` in order, comma separated."]
fn lots_text(lots: &[DesignatedLot]) -> String {
    lots.iter()
        .map(|lot| format!("{}={}", lot.acquisition_lot_id, sats(lot)))
        .collect::<Vec<_>>()
        .join(", ")
}

#[doc = "Designated lots as JSON objects with `acquisition_lot_id` and `quantity_sats`, in order."]
fn lots_json(lots: &[DesignatedLot]) -> Vec<Value> {
    lots.iter()
        .map(|lot| {
            json!({
                "acquisition_lot_id": lot.acquisition_lot_id,
                "quantity_sats": sats(lot),
            })
        })
        .collect()
}

fn designation_json(designation: &LotDesignation) -> Value {
    json!({
        "disposal_lot_id": designation.disposal_lot_id,
        "leg": designation.leg.as_str(),
        "designated_at": designation.designated_at.to_rfc3339(),
        "lots": lots_json(&designation.lots),
    })
}

#![doc = "Human and JSON rendering of typed realized-gains results."]

use std::path::Path;

use clams_engine::{
    DesignationUnused, DisposalRate, RealizedGainsCsvReceipt, RealizedGainsReceipt,
    RealizedGainsRow, RealizedGainsSource,
};
use clams_ledger::Amount;
use clams_lots::Basis;
use clams_reports::realized_gains::{DisposalLeg, GainsTotals, ProceedsValue, SignedGain};
use serde_json::{Value, json};

use crate::{storage::CliResult, table};

#[doc = "The overall status and every reason it is not complete."]
pub(super) fn banner(receipt: &RealizedGainsReceipt) -> String {
    let mut reasons = receipt
        .report
        .coverage()
        .issues()
        .iter()
        .map(|issue| issue.detail().to_owned())
        .collect::<Vec<_>>();
    if receipt.report.coverage().status() != clams_ledger::ReportStatus::Complete {
        reasons.push(format!(
            "journal coverage is {}",
            receipt.report.coverage().status()
        ));
    }
    if receipt.rate_gap_disposals > 0 {
        reasons.push(format!(
            "{} disposals lack a usable rate; run {}",
            receipt.rate_gap_disposals,
            crate::rates::sync_command(&receipt.fiat)
        ));
    }
    if receipt.provisional_disposals > 0 {
        reasons.push(format!(
            "{} disposals are provisional until a policy window or period closes",
            receipt.provisional_disposals
        ));
    }
    if receipt.history_gaps > 0 {
        reasons.push(format!(
            "{} spends exceed earlier postings",
            receipt.history_gaps
        ));
    }
    let status = receipt.status.as_str().to_uppercase();
    if reasons.is_empty() {
        format!("Realized gains status: {status}")
    } else {
        format!("Realized gains status: {status} ({})", reasons.join("; "))
    }
}

#[doc = "One warning line per saved designation the report did not apply."]
pub(super) fn designation_warnings(receipt: &RealizedGainsReceipt) -> Vec<String> {
    receipt
        .unused_designations
        .iter()
        .map(|unused| {
            format!(
                "Warning: lot designation for disposal {} {} was not applied: {}",
                unused.disposal_lot_id,
                leg_name(unused.leg),
                unused_reason(receipt, unused.reason)
            )
        })
        .collect()
}

fn unused_reason(receipt: &RealizedGainsReceipt, reason: DesignationUnused) -> String {
    match reason {
        DesignationUnused::NoDisposal => {
            "no disposal with that lot and leg occurs in the reported networks".to_owned()
        }
        DesignationUnused::Method => format!(
            "cost method {} does not use designations; choose specific identification to apply it",
            crate::report::gains_policy::schedule_text(&receipt.policy)
        ),
    }
}

#[doc = "Column headings of the disposal rows."]
pub(super) const ROW_HEADINGS: [&str; 9] = [
    "Disposed",
    "Leg",
    "Acquired",
    "Sats",
    "Basis",
    "Proceeds",
    "Gain/Loss",
    "Status",
    "Settlement",
];

#[doc = "One row of cells per disposal selection, under [`ROW_HEADINGS`]."]
pub(super) fn rows(receipt: &RealizedGainsReceipt) -> Vec<Vec<String>> {
    receipt
        .rows()
        .iter()
        .map(|row| {
            vec![
                row.disposal_at.to_rfc3339(),
                leg_name(row.leg).to_owned(),
                row.acquisition
                    .as_ref()
                    .map_or_else(String::new, |acquisition| acquisition.at.to_rfc3339()),
                row.quantity.to_string(),
                basis_text(&row.cost_basis),
                proceeds_text(&row.proceeds),
                gain_text(row.gain),
                row.status.as_str().to_owned(),
                row.settlement.as_str().to_owned(),
            ]
        })
        .collect()
}

#[doc = "The fiat, cost method and journal generation line."]
pub(super) fn context_text(receipt: &RealizedGainsReceipt) -> String {
    format!(
        "Fiat {}; cost method {}; journal generation {}",
        receipt.fiat.as_str(),
        crate::report::gains_policy::schedule_text(&receipt.policy),
        receipt.generation.generation.0,
    )
}

#[doc = "The known totals line."]
pub(super) fn totals_text(receipt: &RealizedGainsReceipt) -> CliResult<String> {
    let totals = receipt.report.totals();
    Ok(format!(
        "Known gain/loss {}; known basis {}; known proceeds {}; fee cost {}; disallowed loss {}",
        signed_text(totals.known_gain()?),
        totals.known_basis(),
        totals.known_proceeds(),
        receipt.fee_cost,
        receipt.disallowed_loss,
    ))
}

pub(super) fn table_text(receipt: &RealizedGainsReceipt) -> CliResult<String> {
    let header = std::iter::once(banner(receipt))
        .chain(designation_warnings(receipt))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(format!(
        "{header}\n{}\n{}\n{}",
        context_text(receipt),
        table::render(&ROW_HEADINGS, &rows(receipt)),
        totals_text(receipt)?,
    ))
}

pub(super) fn csv_receipt(
    receipt: &RealizedGainsCsvReceipt,
    destination: &Path,
    json_output: bool,
) -> CliResult<String> {
    if json_output {
        let networks = receipt
            .networks
            .iter()
            .map(|network| {
                Ok(json!({
                    "network": network.network, "status": network.status.as_str(),
                    "row_count": network.row_count, "rate_gap_disposals": network.rate_gap_disposals,
                    "history_gaps": network.history_gaps,
                    "totals": totals_json(&network.totals, network.fee_cost)?,
                }))
            })
            .collect::<CliResult<Vec<_>>>()?;
        Ok(crate::presentation::format_json(&json!({
            "schema": "clams.realized-gains-csv.v1", "destination": destination,
            "preserved_previous": receipt.preserved_previous, "generation": receipt.generation,
            "root_revision": receipt.root_revision, "file_bytes": receipt.file_bytes,
            "networks": networks,
        }))?)
    } else {
        let networks = receipt
            .networks
            .iter()
            .map(|network| {
                format!(
                    "{}: {} rows ({})",
                    network.network, network.row_count, network.status
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        Ok(format!(
            "Exported realized gains to {}: {networks}{}",
            destination.display(),
            crate::report::output_file::preserved_text(receipt.preserved_previous.as_deref())
        ))
    }
}

pub(super) fn receipt_json(receipt: &RealizedGainsReceipt) -> CliResult<Value> {
    let range = receipt.report.range();
    Ok(json!({
        "network": receipt.network,
        "status": receipt.status.as_str(),
        "complete": receipt.status == clams_ledger::ReportStatus::Complete,
        "banner": banner(receipt),
        "generation": receipt.generation.generation,
        "fiat": receipt.fiat.as_str(),
        "gains_policies": crate::report::gains_policy::schedule_json(&receipt.policy),
        "provisional_disposals": receipt.provisional_disposals,
        "disallowed_loss": receipt.disallowed_loss.to_string(),
        "journal_coverage": receipt.report.coverage().status().as_str(),
        "period": {
            "from": range.start().map(|time| time.to_rfc3339()),
            "to": range.end().map(|time| time.to_rfc3339()),
        },
        "rate_gap_disposals": receipt.rate_gap_disposals,
        "next_command": (receipt.rate_gap_disposals > 0).then(|| crate::rates::sync_command(&receipt.fiat)),
        "history_gaps": receipt.history_gaps,
        "totals": totals_json(receipt.report.totals(), receipt.fee_cost)?,
        "unused_designations": receipt.unused_designations.iter().map(|unused| json!({
            "disposal_lot_id": unused.disposal_lot_id,
            "leg": leg_name(unused.leg),
            "reason": unused.reason.as_str(),
            "message": unused_reason(receipt, unused.reason),
        })).collect::<Vec<_>>(),
        "rows": receipt.rows().iter().map(row_json).collect::<Vec<_>>(),
    }))
}

fn totals_json(totals: &GainsTotals, fee_cost: Amount) -> CliResult<Value> {
    Ok(json!({
        "quantity": totals.quantity().to_string(),
        "known_basis": totals.known_basis().to_string(),
        "known_proceeds": totals.known_proceeds().to_string(),
        "known_gain": signed_text(totals.known_gain()?),
        "unknown_basis_quantity": totals.unknown_basis_quantity().to_string(),
        "unknown_proceeds_quantity": totals.unknown_proceeds_quantity().to_string(),
        "unvalued_quantity": totals.unvalued_quantity().to_string(),
        "selections": totals.selection_count(),
        "disposals": totals.disposal_count(),
        "fee_cost": fee_cost.to_string(),
    }))
}

fn row_json(row: &RealizedGainsRow) -> Value {
    let acquisition = row.acquisition.as_ref();
    let source = acquisition.and_then(|acquisition| acquisition.source.as_ref());
    json!({
        "disposal_lot_id": row.disposal_lot_id,
        "disposal_event_id": row.disposal_source.event_id().as_str(),
        "disposal_journal_id": row.disposal_source.journal_id().as_str(),
        "disposal_note": row.disposal_source.note(),
        "disposal_connections": source_connections(&row.disposal_source),
        "disposal_at": row.disposal_at.to_rfc3339(),
        "leg": leg_name(row.leg),
        "acquisition_lot_id": acquisition.map(|acquisition| acquisition.lot_id.as_str()),
        "acquisition_event_id": source.map(|source| source.event_id().as_str()),
        "acquisition_journal_id": source.map(|source| source.journal_id().as_str()),
        "acquisition_note": source.and_then(RealizedGainsSource::note),
        "acquisition_connections": source.map(source_connections),
        "acquisition_at": acquisition.map(|acquisition| acquisition.at.to_rfc3339()),
        "quantity_sats": row.quantity.to_string(),
        "cost_basis": basis_json(&row.cost_basis),
        "proceeds": proceeds_json(&row.proceeds),
        "gain": row.gain.map(signed_text),
        "status": row.status.as_str(),
        "rate": rate_json(&row.rate),
        "cost_method": row.method.as_str(),
        "settlement": row.settlement.as_str(),
        "matched_by": row.matched_by.as_text(),
        "basis_adjustment": row.basis_adjustment.map(|amount| amount.to_string()),
        "disallowed_loss": row.disallowed_loss.map(|amount| amount.to_string()),
        "designated_at": row.designated_at.map(|time| time.to_rfc3339()),
    })
}

fn source_connections(source: &RealizedGainsSource) -> Vec<Value> {
    source
        .connections()
        .iter()
        .map(|connection| {
            json!({
                "id": connection.id.to_string(), "label": connection.label,
                "network": connection.network, "deleted": connection.deleted,
            })
        })
        .collect()
}

const fn leg_name(leg: DisposalLeg) -> &'static str {
    match leg {
        DisposalLeg::Principal => "principal",
        DisposalLeg::Fee => "fee",
    }
}

fn basis_json(basis: &Basis) -> Value {
    match basis {
        Basis::Known(amount) => json!({"known": amount.to_string()}),
        Basis::Unknown { reference } => {
            json!({"known": null, "unknown_evidence": reference.as_str()})
        }
    }
}

fn proceeds_json(proceeds: &ProceedsValue) -> Value {
    match proceeds {
        ProceedsValue::Known(amount) => json!({"known": amount.to_string()}),
        ProceedsValue::Unknown { reference } => {
            json!({"known": null, "unknown_evidence": reference.as_str()})
        }
    }
}

fn proceeds_text(proceeds: &ProceedsValue) -> String {
    proceeds
        .known()
        .map_or_else(|| "unknown".to_owned(), |amount| amount.to_string())
}

fn basis_text(basis: &Basis) -> String {
    match basis {
        Basis::Known(amount) => amount.to_string(),
        Basis::Unknown { .. } => "unknown".to_owned(),
    }
}

fn gain_text(gain: Option<SignedGain>) -> String {
    gain.map_or_else(|| "n/a".to_owned(), signed_text)
}

fn signed_text(gain: SignedGain) -> String {
    match gain {
        SignedGain::Gain(amount) => amount.to_string(),
        SignedGain::Loss(amount) => format!("-{amount}"),
    }
}

fn rate_json(rate: &DisposalRate) -> Value {
    match rate {
        DisposalRate::Journal => json!({ "state": "journal" }),
        DisposalRate::Applied { hour, rate } => json!({
            "state": "applied",
            "disposal_hour": hour.unix_seconds(),
            "rate_hour": rate.at().unix_seconds(),
            "price": rate.price().to_string(),
            "source": rate.source().as_str(),
            "granularity": rate.granularity().as_str(),
        }),
        DisposalRate::Stale {
            hour,
            rate,
            age_hours,
        } => json!({
            "state": "stale",
            "disposal_hour": hour.unix_seconds(),
            "rate_hour": rate.at().unix_seconds(),
            "price": rate.price().to_string(),
            "source": rate.source().as_str(),
            "granularity": rate.granularity().as_str(),
            "age_hours": age_hours,
        }),
        DisposalRate::Missing { hour } => json!({
            "state": "missing",
            "disposal_hour": hour.unix_seconds(),
        }),
    }
}

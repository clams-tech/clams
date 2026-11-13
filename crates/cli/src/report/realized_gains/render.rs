#![doc = "Human and JSON rendering of typed realized-gains results."]

use std::path::Path;

use clams_engine::{
    DisposalRate, RealizedGainsCsvReceipt, RealizedGainsReceipt, RealizedGainsRow,
    RealizedGainsSource,
};
use clams_ledger::Amount;
use clams_lots::Basis;
use clams_reports::realized_gains::{DisposalLeg, GainsTotals, ProceedsValue, SignedGain};
use serde_json::{Value, json};

use crate::{storage::CliResult, table};

fn banner(receipt: &RealizedGainsReceipt) -> String {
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
            "{} disposals lack a usable rate",
            receipt.rate_gap_disposals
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

pub(super) fn table_text(receipt: &RealizedGainsReceipt) -> CliResult<String> {
    let rows = receipt
        .rows()
        .iter()
        .map(|row| {
            vec![
                row.disposal_at.to_rfc3339(),
                leg_name(row.leg).to_owned(),
                row.acquisition_at.to_rfc3339(),
                row.quantity.to_string(),
                basis_text(&row.cost_basis),
                proceeds_text(&row.proceeds),
                gain_text(row.gain),
                row.status.as_str().to_owned(),
            ]
        })
        .collect::<Vec<_>>();
    let headers = [
        "Disposed",
        "Leg",
        "Acquired",
        "Sats",
        "Basis",
        "Proceeds",
        "Gain/Loss",
        "Status",
    ];
    let totals = receipt.report.totals();
    Ok(format!(
        "{}\nFiat {}; lot method {}; journal generation {}\n{}\nKnown gain/loss {}; known basis {}; known proceeds {}; fee cost {}",
        banner(receipt),
        receipt.fiat.as_str(),
        receipt.report.policy().as_str(),
        receipt.generation.generation.0,
        table::render(&headers, &rows),
        signed_text(totals.known_gain()?),
        totals.known_basis(),
        totals.known_proceeds(),
        receipt.fee_cost,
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
        let previous = receipt
            .preserved_previous
            .as_ref()
            .map_or_else(String::new, |path| {
                format!("; preserved previous output at {}", path.display())
            });
        Ok(format!(
            "Exported realized gains to {}: {networks}{previous}",
            destination.display()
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
        "selection_policy": receipt.report.policy().as_str(),
        "journal_coverage": receipt.report.coverage().status().as_str(),
        "period": {
            "from": range.start().map(|time| time.to_rfc3339()),
            "to": range.end().map(|time| time.to_rfc3339()),
        },
        "rate_gap_disposals": receipt.rate_gap_disposals,
        "history_gaps": receipt.history_gaps,
        "totals": totals_json(receipt.report.totals(), receipt.fee_cost)?,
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
    json!({
        "disposal_lot_id": row.disposal_lot_id,
        "disposal_event_id": row.disposal_source.event_id().as_str(),
        "disposal_journal_id": row.disposal_source.journal_id().as_str(),
        "disposal_note": row.disposal_source.note(),
        "disposal_connections": source_connections(&row.disposal_source),
        "disposal_at": row.disposal_at.to_rfc3339(),
        "leg": leg_name(row.leg),
        "acquisition_lot_id": row.acquisition_lot_id,
        "acquisition_event_id": row.acquisition_source.as_ref().map(|source| source.event_id().as_str()),
        "acquisition_journal_id": row.acquisition_source.as_ref().map(|source| source.journal_id().as_str()),
        "acquisition_note": row.acquisition_source.as_ref().and_then(|source| source.note()),
        "acquisition_connections": row.acquisition_source.as_ref().map(source_connections),
        "acquisition_at": row.acquisition_at.to_rfc3339(),
        "quantity_sats": row.quantity.to_string(),
        "cost_basis": basis_json(&row.cost_basis),
        "proceeds": proceeds_json(&row.proceeds),
        "gain": row.gain.map(signed_text),
        "status": row.status.as_str(),
        "rate": rate_json(&row.rate),
        "selection_policy": row.policy.as_str(),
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

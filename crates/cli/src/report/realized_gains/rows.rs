#![doc = "JSON serialization of individual realized-gains disposal rows and their rate/gain fields."]

use clams_engine::{DisposalRate, RealizedGainsRow, RealizedGainsSource};
use clams_ledger::Timestamp;
use clams_reports::realized_gains::{DisposalLeg, ProceedsValue, SignedGain};
use serde_json::{Value, json};

use crate::report::lots::json::{amount_json, basis_json, signed_amount_json, signed_json};

pub(super) fn row_json(row: &RealizedGainsRow) -> Value {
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
        "holding_period_start": acquisition
            .and_then(|acquisition| acquisition.holding_period_start)
            .map(clams_ledger::Timestamp::to_rfc3339),
        "quantity": amount_json(row.quantity),
        "cost_basis": basis_json(&row.cost_basis),
        "proceeds": proceeds_json(&row.proceeds),
        "gross_proceeds": proceeds_json(&row.gross_proceeds),
        "selling_expense": row.selling_expense.map(amount_json),
        "gain": row.gain.map(gain_json),
        "status": row.status.as_str(),
        "rate": rate_json(&row.rate),
        "cost_method": row.method.as_str(),
        "settlement": row.settlement.as_str(),
        "matched_by": row.matched_by.as_text(),
        "basis_adjustment": row.basis_adjustment.map(amount_json),
        "disallowed_loss": row.disallowed_loss.map(amount_json),
        "designated_at": row.designated_at.map(clams_ledger::Timestamp::to_rfc3339),
        "treatment": treatment_name(row.treatment),
        "grandfathered": row.grandfathered,
        "activity_kind": row.disposal_source.activity_kind(),
        "portfolio": row.portfolio.as_ref().map(|terms| json!({
            "portfolio_value": terms.portfolio_value.map(amount_json),
            "pta_before": basis_json(&terms.pta_before),
            "pta_after": basis_json(&terms.pta_after),
        })),
    })
}

const fn treatment_name(treatment: clams_lots::DisposalTreatment) -> &'static str {
    match treatment {
        clams_lots::DisposalTreatment::Taxable => "taxable",
        clams_lots::DisposalTreatment::NonRealization => "non_realization",
        clams_lots::DisposalTreatment::WriteOff => "write_off",
        _ => "unknown",
    }
}

fn source_connections(source: &RealizedGainsSource) -> Vec<Value> {
    source
        .connections()
        .iter()
        .map(|connection| {
            json!({
                "id": connection.id.to_string(),
                "label": connection.label,
                "network": connection.network,
                "deleted": connection.lifecycle == clams_engine::api::RecordLifecycle::Deleted,
            })
        })
        .collect()
}

pub(super) const fn leg_name(leg: DisposalLeg) -> &'static str {
    match leg {
        DisposalLeg::Principal => "principal",
        DisposalLeg::Fee => "fee",
        _ => "unknown",
    }
}

fn proceeds_json(proceeds: &ProceedsValue) -> Value {
    match proceeds {
        ProceedsValue::Known(amount) => {
            json!({"kind": "known", "amount": signed_amount_json(*amount)})
        }
        ProceedsValue::Unknown { reference } => {
            json!({"kind": "unknown", "evidence": reference.as_str()})
        }
    }
}

pub(super) fn gain_json(gain: SignedGain) -> Value {
    match gain {
        SignedGain::Gain(amount) => signed_json("gain", amount),
        SignedGain::Loss(amount) => signed_json("loss", amount),
    }
}

fn hour_rfc3339(hour: clams_rates::UtcHour) -> Option<String> {
    Timestamp::from_timestamp(hour.unix_seconds(), 0).map(clams_ledger::Timestamp::to_rfc3339)
}

fn rate_json(rate: &DisposalRate) -> Value {
    match rate {
        DisposalRate::Journal => json!({ "status": "journal", "rate": null, "age_hours": null }),
        DisposalRate::Applied { hour, rate } => json!({
            "status": "found",
            "disposal_at": hour_rfc3339(*hour),
            "rate": crate::rates::rate_json(rate),
            "age_hours": null,
        }),
        DisposalRate::Stale {
            hour,
            rate,
            age_hours,
        } => json!({
            "status": "stale",
            "disposal_at": hour_rfc3339(*hour),
            "rate": crate::rates::rate_json(rate),
            "age_hours": age_hours,
        }),
        DisposalRate::Missing { hour } => json!({
            "status": "missing",
            "disposal_at": hour_rfc3339(*hour),
            "rate": null,
            "age_hours": null,
        }),
        _ => json!({ "status": "unknown", "rate": null, "age_hours": null }),
    }
}

#![doc = "Text cells, receipts and JSON of typed realized-gains results."]

use std::path::Path;

use clams_engine::{
    DesignationUnused, DisposalRate, RealizedGainsCsvReceipt, RealizedGainsReceipt,
    RealizedGainsRow, RealizedGainsSource,
};
use clams_ledger::{Amount, Timestamp};
use clams_reports::realized_gains::{DisposalLeg, GainsTotals, ProceedsValue, SignedGain};
use serde_json::{Value, json};

use crate::{
    report::lots::json::{amount_json, basis_json, signed_amount_json, signed_json},
    storage::CliResult,
};

#[doc = "The overall status and every reason it is not complete, as the JSON banner."]
fn banner(receipt: &RealizedGainsReceipt) -> String {
    let reasons = incomplete_reasons(receipt);
    let status = receipt.status.as_str().to_uppercase();
    if reasons.is_empty() {
        format!("Realized gains status: {status}")
    } else {
        format!("Realized gains status: {status} ({})", reasons.join("; "))
    }
}

#[doc = "Every reason the report is not complete; none when it is."]
pub(super) fn incomplete_reasons(receipt: &RealizedGainsReceipt) -> Vec<String> {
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
    reasons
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
        _ => "designation could not be applied".to_owned(),
    }
}

pub(super) fn csv_receipt(
    receipt: &RealizedGainsCsvReceipt,
    destination: &Path,
    json_output: bool,
) -> CliResult<String> {
    if json_output || crate::presentation::plain() {
        let networks = receipt
            .networks
            .iter()
            .map(|network| {
                Ok(json!({
                    "network": network.network, "status": network.status.as_str(),
                    "row_count": network.row_count, "rate_gap_disposals": network.rate_gap_disposals,
                    "history_gaps": network.history_gaps,
                    "disallowed_loss": amount_json(network.disallowed_loss),
                    "totals": totals_json(&network.totals, network.fee_cost)?,
                }))
            })
            .collect::<CliResult<Vec<_>>>()?;
        let value = json!({
            "schema": "clams.realized-gains-csv.v1", "destination": destination,
            "preserved_previous": receipt.preserved_previous, "generation": receipt.generation,
            "root_revision": receipt.root_revision, "file_bytes": receipt.file_bytes,
            "networks": networks,
        });
        return if json_output {
            Ok(crate::presentation::format_json(&value)?)
        } else {
            Ok(crate::presentation::plain_record(&value))
        };
    }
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

pub(super) fn bounded_document(receipts: &[RealizedGainsReceipt]) -> CliResult<String> {
    let headers = receipts
        .iter()
        .map(ReceiptHeader::build)
        .collect::<CliResult<Vec<_>>>()?;
    let document = StreamingDocument {
        schema: "clams.realized-gains.v1",
        networks: headers,
    };
    crate::report::bounded::bounded_render(&document)
}

#[derive(serde::Serialize)]
struct StreamingDocument<'a> {
    schema: &'static str,
    networks: Vec<ReceiptHeader<'a>>,
}

#[derive(serde::Serialize)]
struct ReceiptHeader<'a> {
    network: &'a str,
    status: &'static str,
    complete: bool,
    banner: String,
    generation: clams_ledger::Generation,
    fiat: &'a str,
    gains_policies: Value,
    provisional_disposals: u64,
    disallowed_loss: Value,
    journal_coverage: &'static str,
    range: Value,
    rate_gap_disposals: u64,
    next_command: Option<String>,
    history_gaps: u64,
    totals: Value,
    summary: Value,
    unused_designations: Vec<Value>,
    rows: StreamingRows<'a>,
}

impl<'a> ReceiptHeader<'a> {
    fn build(receipt: &'a RealizedGainsReceipt) -> CliResult<Self> {
        let range = receipt.report.range();
        Ok(Self {
            network: &receipt.network,
            status: receipt.status.as_str(),
            complete: receipt.status == clams_ledger::ReportStatus::Complete,
            banner: banner(receipt),
            generation: receipt.generation.generation,
            fiat: receipt.fiat.as_str(),
            gains_policies: crate::report::gains_policy::schedule_json(&receipt.policy),
            provisional_disposals: receipt.provisional_disposals,
            disallowed_loss: amount_json(receipt.disallowed_loss),
            journal_coverage: receipt.report.coverage().status().as_str(),
            range: json!({
                "from": range.start().map(clams_ledger::Timestamp::to_rfc3339),
                "to": range.end().map(clams_ledger::Timestamp::to_rfc3339),
                "endpoints_inclusive": false,
            }),
            rate_gap_disposals: receipt.rate_gap_disposals,
            next_command: (receipt.rate_gap_disposals > 0)
                .then(|| crate::rates::sync_command(&receipt.fiat)),
            history_gaps: receipt.history_gaps,
            totals: totals_json(receipt.report.totals(), receipt.fee_cost)?,
            summary: json!({
                "opening_quantity": amount_json(receipt.summary.opening_quantity),
                "opening_basis": basis_json(&receipt.summary.opening_basis),
                "acquired_quantity": amount_json(receipt.summary.acquired_quantity),
                "acquired_basis": basis_json(&receipt.summary.acquired_basis),
                "closing_quantity": amount_json(receipt.summary.closing_quantity),
                "closing_basis": basis_json(&receipt.summary.closing_basis),
            }),
            unused_designations: receipt
                .unused_designations
                .iter()
                .map(|unused| {
                    json!({
                        "disposal_lot_id": unused.disposal_lot_id,
                        "leg": leg_name(unused.leg),
                        "reason": unused.reason.as_str(),
                        "message": unused_reason(receipt, unused.reason),
                    })
                })
                .collect(),
            rows: StreamingRows(receipt.rows()),
        })
    }
}

struct StreamingRows<'a>(&'a [RealizedGainsRow]);

impl serde::Serialize for StreamingRows<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq as _;
        let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
        for row in self.0 {
            seq.serialize_element(&row_json(row))?;
        }
        seq.end()
    }
}

fn totals_json(totals: &GainsTotals, fee_cost: Amount) -> CliResult<Value> {
    Ok(json!({
        "quantity": amount_json(totals.quantity()),
        "known_basis": amount_json(totals.known_basis()),
        "known_proceeds": signed_amount_json(totals.known_proceeds()),
        "known_gain": gain_json(totals.known_gain()?),
        "known_return_percent": totals.known_return_percent()?.map(|percent| percent.to_string()),
        "unknown_basis_quantity": amount_json(totals.unknown_basis_quantity()),
        "unknown_proceeds_quantity": amount_json(totals.unknown_proceeds_quantity()),
        "unvalued_quantity": amount_json(totals.unvalued_quantity()),
        "selections": totals.selection_count(),
        "disposals": totals.disposal_count(),
        "fee_cost": amount_json(fee_cost),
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
                "id": connection.id.to_string(), "label": connection.label,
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

fn gain_json(gain: SignedGain) -> Value {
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

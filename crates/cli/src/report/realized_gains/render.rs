#![doc = "Text cells, receipts and JSON of typed realized-gains results."]

use std::path::Path;

use clams_engine::{
    DesignationUnused, DisposalRate, RealizedGainsCsvReceipt, RealizedGainsReceipt,
    RealizedGainsRow, RealizedGainsSource,
};
use clams_ledger::Amount;
use clams_lots::Basis;
use clams_reports::realized_gains::{DisposalLeg, GainsTotals, ProceedsValue, SignedGain};
use serde_json::{Value, json};

use crate::storage::CliResult;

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
    }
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
                    "disallowed_loss": network.disallowed_loss.to_string(),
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
    disallowed_loss: String,
    journal_coverage: &'static str,
    period: Value,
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
            disallowed_loss: receipt.disallowed_loss.to_string(),
            journal_coverage: receipt.report.coverage().status().as_str(),
            period: json!({
                "from": range.start().map(|time| time.to_rfc3339()),
                "to": range.end().map(|time| time.to_rfc3339()),
            }),
            rate_gap_disposals: receipt.rate_gap_disposals,
            next_command: (receipt.rate_gap_disposals > 0)
                .then(|| crate::rates::sync_command(&receipt.fiat)),
            history_gaps: receipt.history_gaps,
            totals: totals_json(receipt.report.totals(), receipt.fee_cost)?,
            summary: json!({
                "opening_quantity_sats": receipt.summary.opening_quantity.to_string(),
                "opening_basis": basis_json(&receipt.summary.opening_basis),
                "acquired_quantity_sats": receipt.summary.acquired_quantity.to_string(),
                "acquired_basis": basis_json(&receipt.summary.acquired_basis),
                "closing_quantity_sats": receipt.summary.closing_quantity.to_string(),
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
        "quantity": totals.quantity().to_string(),
        "known_basis": totals.known_basis().to_string(),
        "known_proceeds": totals.known_proceeds().to_string(),
        "known_gain": signed_text(totals.known_gain()?),
        "known_return_percent": totals.known_return_percent()?.map(|percent| percent.to_string()),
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
        "holding_period_start": acquisition
            .and_then(|acquisition| acquisition.holding_period_start)
            .map(|time| time.to_rfc3339()),
        "quantity_sats": row.quantity.to_string(),
        "cost_basis": basis_json(&row.cost_basis),
        "proceeds": proceeds_json(&row.proceeds),
        "gross_proceeds": proceeds_json(&row.gross_proceeds),
        "selling_expense": row.selling_expense.map(|amount| amount.to_string()),
        "gain": row.gain.map(signed_text),
        "status": row.status.as_str(),
        "rate": rate_json(&row.rate),
        "cost_method": row.method.as_str(),
        "settlement": row.settlement.as_str(),
        "matched_by": row.matched_by.as_text(),
        "basis_adjustment": row.basis_adjustment.map(|amount| amount.to_string()),
        "disallowed_loss": row.disallowed_loss.map(|amount| amount.to_string()),
        "designated_at": row.designated_at.map(|time| time.to_rfc3339()),
        "treatment": treatment_name(row.treatment),
        "grandfathered": row.grandfathered,
        "activity_kind": row.disposal_source.activity_kind(),
        "portfolio": row.portfolio.as_ref().map(|terms| json!({
            "portfolio_value": terms.portfolio_value.map(|amount| amount.to_string()),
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
    }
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

pub(super) const fn leg_name(leg: DisposalLeg) -> &'static str {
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

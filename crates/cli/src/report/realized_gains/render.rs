#![doc = "Text cells, receipts and JSON of typed realized-gains results."]

use std::path::Path;

use clams_engine::{
    DesignationUnused, RealizedGainsCsvReceipt, RealizedGainsReceipt, RealizedGainsRow,
};
use clams_ledger::Amount;
use clams_reports::realized_gains::GainsTotals;
use serde_json::{Value, json};

pub(super) use super::rows::leg_name;
use super::rows::{gain_json, row_json};
use crate::{
    report::lots::json::{amount_json, basis_json, signed_amount_json},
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

const MISSING_HISTORY_DETAIL: &str = "earlier acquisition history is missing";

#[doc = "Every reason the report is not complete; none when it is."]
pub(super) fn incomplete_reasons(receipt: &RealizedGainsReceipt) -> Vec<String> {
    let mut grouped: Vec<(&str, usize)> = Vec::new();
    for issue in receipt.report.coverage().issues() {
        let detail = issue.detail();
        if receipt.history_gaps > 0 && detail == MISSING_HISTORY_DETAIL {
            continue;
        }
        if let Some((_, count)) = grouped.iter_mut().find(|(existing, _)| *existing == detail) {
            *count = count.saturating_add(1);
        } else {
            grouped.push((detail, 1));
        }
    }
    let mut reasons = grouped
        .into_iter()
        .map(|(detail, count)| {
            if count == 1 {
                detail.to_owned()
            } else {
                format!("{count}x {detail}")
            }
        })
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
        let noun = if receipt.history_gaps == 1 {
            "history gap"
        } else {
            "history gaps"
        };
        reasons.push(format!(
            "{} {noun} ({MISSING_HISTORY_DETAIL}; inspect unknown-basis rows with `clams report realized-gains --json`)",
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

pub(super) fn bounded_document(
    read: &clams_engine::EngineRead<'_>,
    receipts: &[RealizedGainsReceipt],
    summary_only: bool,
    window: crate::report::pagination::PageWindow,
    next: Option<&str>,
) -> CliResult<String> {
    let headers = receipts
        .iter()
        .map(|receipt| ReceiptHeader::build(read, receipt, summary_only, window))
        .collect::<CliResult<Vec<_>>>()?;
    let document = StreamingDocument {
        schema: "clams.realized-gains.v1",
        summary_only,
        next,
        networks: headers,
    };
    crate::report::bounded::bounded_render(&document)
}

#[derive(serde::Serialize)]
struct StreamingDocument<'a> {
    schema: &'static str,
    summary_only: bool,
    next: Option<&'a str>,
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
    latest_rate_at: Option<String>,
    next_command: Option<String>,
    history_gaps: u64,
    totals: Value,
    summary: Value,
    unused_designations: Vec<Value>,
    total_rows: usize,
    rows: StreamingRows<'a>,
}

impl<'a> ReceiptHeader<'a> {
    fn build(
        read: &clams_engine::EngineRead<'_>,
        receipt: &'a RealizedGainsReceipt,
        summary_only: bool,
        window: crate::report::pagination::PageWindow,
    ) -> CliResult<Self> {
        let range = receipt.report.range();
        let all_rows = receipt.rows();
        let rows = if summary_only {
            &[]
        } else {
            window.slice(all_rows)
        };
        let (latest_rate_at, rates_recent) =
            crate::report::fiat::latest_rate_info(read, &receipt.fiat)?;
        let next_command = if receipt.rate_gap_disposals == 0 {
            None
        } else if rates_recent {
            latest_rate_at
                .as_deref()
                .map(|ts| format!("clams report realized-gains --to {ts}"))
        } else {
            Some(crate::rates::sync_command(&receipt.fiat))
        };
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
            latest_rate_at,
            next_command,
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
            total_rows: all_rows.len(),
            rows: StreamingRows(rows),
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

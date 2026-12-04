#![doc = r" Translates realized-gains receipts and rows into plugin host wire types."]

use clams_ledger::Amount;
use clams_plugin_host::{
    ReportAcquisition, ReportConnection, ReportNetwork, ReportNetworkSummary, ReportRow,
    ReportUnusedDesignation,
};

use super::ReportExportError;
use crate::lots::{DisposalRate, RealizedGainsReceipt, RealizedGainsRow};

pub(super) fn qty_msat(quantity: Amount, context: &str) -> Result<u64, ReportExportError> {
    let refused = || ReportExportError::Quantity(context.to_owned());
    if quantity.precision() != 3 {
        return Err(refused());
    }
    u64::try_from(quantity.value().mantissa()).or(Err(refused()))
}

fn rate_fields(rate: &DisposalRate) -> (Option<String>, Option<String>) {
    match rate {
        DisposalRate::Applied { rate, .. } => (
            Some(rate.price().to_string()),
            Some(rate.source().as_str().to_owned()),
        ),
        DisposalRate::Journal | DisposalRate::Stale { .. } | DisposalRate::Missing { .. } => {
            (None, None)
        }
    }
}

pub(super) fn report_row(row: &RealizedGainsRow, asset: &str) -> ReportRow {
    let (rate_price, rate_source) = rate_fields(&row.rate);
    ReportRow {
        disposal_id: row.disposal_lot_id.clone(),
        acquisition: row
            .acquisition
            .as_ref()
            .map(|acquisition| ReportAcquisition {
                id: acquisition.lot_id.clone(),
                acquired_at: acquisition.at,
                evidence: acquisition.evidence.clone(),
            }),
        asset: asset.to_owned(),
        quantity: row.quantity,
        disposed_at: row.disposal_at,
        leg: row.leg,
        proceeds: row.proceeds.clone(),
        cost_basis: row.cost_basis.clone(),
        gain: row.gain,
        status: row.status.as_str().to_owned(),
        settlement: row.settlement,
        matched_by: row.matched_by,
        designated_at: row.designated_at,
        connections: row
            .disposal_source
            .connections()
            .iter()
            .map(|connection| ReportConnection {
                id: connection.id.to_string(),
                label: connection.label.clone(),
            })
            .collect(),
        disallowed_loss: row.disallowed_loss,
        gross_proceeds: row.gross_proceeds.clone(),
        selling_expense: row.selling_expense,
        basis_adjustment: row.basis_adjustment,
        holding_period_start: row
            .acquisition
            .as_ref()
            .and_then(|acquisition| acquisition.holding_period_start),
        treatment: row.treatment,
        grandfathered: row.grandfathered,
        activity_kind: row.disposal_source.activity_kind().to_owned(),
        note: row.disposal_source.note().map(str::to_owned),
        rate_price,
        rate_source,
        portfolio: row.portfolio.clone(),
        cost_method: row.method,
        disposal_evidence: row.disposal_evidence.clone(),
        tags: row.disposal_source.tags().to_vec(),
    }
}

pub(super) fn unused_designations(receipt: &RealizedGainsReceipt) -> Vec<ReportUnusedDesignation> {
    receipt
        .unused_designations
        .iter()
        .map(|unused| ReportUnusedDesignation {
            disposal_id: unused.disposal_lot_id.clone(),
            leg: unused.leg,
            reason: unused.reason.as_str().to_owned(),
        })
        .collect()
}

pub(super) fn network_summary(receipt: &RealizedGainsReceipt, asset: &str) -> ReportNetworkSummary {
    ReportNetworkSummary::from_network(&ReportNetwork {
        network: receipt.network.clone(),
        asset: asset.to_owned(),
        status: receipt.status,
        rows: Vec::new(),
        fee_cost: receipt.fee_cost,
        disallowed_loss: receipt.disallowed_loss,
        rate_gap_disposals: receipt.rate_gap_disposals,
        provisional_disposals: receipt.provisional_disposals,
        history_gaps: receipt.history_gaps,
        opening_quantity: receipt.summary.opening_quantity,
        opening_basis: receipt.summary.opening_basis.clone(),
        acquired_quantity: receipt.summary.acquired_quantity,
        acquired_basis: receipt.summary.acquired_basis.clone(),
        closing_quantity: receipt.summary.closing_quantity,
        closing_basis: receipt.summary.closing_basis.clone(),
        unused_designations: unused_designations(receipt),
    })
}

pub(super) fn network(receipt: &RealizedGainsReceipt, asset: &str) -> ReportNetwork {
    ReportNetwork {
        network: receipt.network.clone(),
        asset: asset.to_owned(),
        status: receipt.status,
        rows: receipt
            .rows()
            .iter()
            .map(|row| report_row(row, asset))
            .collect(),
        fee_cost: receipt.fee_cost,
        disallowed_loss: receipt.disallowed_loss,
        rate_gap_disposals: receipt.rate_gap_disposals,
        provisional_disposals: receipt.provisional_disposals,
        history_gaps: receipt.history_gaps,
        opening_quantity: receipt.summary.opening_quantity,
        opening_basis: receipt.summary.opening_basis.clone(),
        acquired_quantity: receipt.summary.acquired_quantity,
        acquired_basis: receipt.summary.acquired_basis.clone(),
        closing_quantity: receipt.summary.closing_quantity,
        closing_basis: receipt.summary.closing_basis.clone(),
        unused_designations: unused_designations(receipt),
    }
}

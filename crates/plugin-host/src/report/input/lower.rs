#![doc = r" Lowers a render request into `clams:report@1.0.0` one-shot or streaming inputs."]

use clams_ledger::{DateTime, Utc, Zone};
use clams_lots::{DisposalTreatment, MatchedBy, Settlement};
use clams_reports::holding_period::HoldingPeriods;
use clams_reports::realized_gains::DisposalLeg;

use super::super::wit;
use super::datasets::{
    lower_balance_sheet, lower_holdings, lower_journal_row, lower_lightning_pnl, lower_unused,
};
use super::{ReportNetwork, ReportRequest, ReportRow, basis, gain, proceeds, status};
use crate::manifest::{OptionValue, PluginOption};

const fn treatment_str(treatment: DisposalTreatment) -> &'static str {
    match treatment {
        DisposalTreatment::Taxable => "taxable",
        DisposalTreatment::NonRealization => "non_realization",
        DisposalTreatment::WriteOff => "write_off",
    }
}

fn option(option: &PluginOption) -> wit::input::PluginOption {
    wit::input::PluginOption {
        name: option.name.clone(),
        value: match &option.value {
            OptionValue::Text(text) => wit::input::OptionValue::Text(text.clone()),
            OptionValue::TextList(items) => wit::input::OptionValue::TextList(items.clone()),
            OptionValue::Flag(flag) => wit::input::OptionValue::Flag(*flag),
            OptionValue::Integer(number) => wit::input::OptionValue::Integer(*number),
            OptionValue::Decimal(text) => wit::input::OptionValue::Decimal(text.clone()),
            OptionValue::Date(text) => wit::input::OptionValue::Date(text.clone()),
        },
    }
}

fn matched_by(matched_by: MatchedBy) -> wit::input::MatchedBy {
    match matched_by {
        MatchedBy::Method => wit::input::MatchedBy::Method,
        MatchedBy::Designation => wit::input::MatchedBy::Designation,
        MatchedBy::Rule(rule) => wit::input::MatchedBy::Rule(rule.as_text()),
        MatchedBy::Pool => wit::input::MatchedBy::Pool,
    }
}

fn lower_tax_year(request: &ReportRequest) -> wit::input::TaxYear {
    wit::input::TaxYear {
        year: request.tax_year.year(),
        first_day: request.tax_year.first_day().format("%Y-%m-%d").to_string(),
        last_day: request.tax_year.last_day().format("%Y-%m-%d").to_string(),
        start: request.tax_year.start().timestamp(),
        end: request.tax_year.end().timestamp(),
        time_zone: request.tax_year.zone().to_string(),
    }
}

fn lower_license(request: &ReportRequest) -> Option<wit::License> {
    request.license.as_ref().map(|license| wit::License {
        message: license.message().to_vec(),
        signature: license.signature().to_vec(),
        now: request.now,
    })
}

impl ReportRequest {
    #[doc = r" Lowers the request into the one-shot WIT input, labelling each row from `periods`."]
    pub(crate) fn lower(&self, periods: Option<&HoldingPeriods>) -> wit::input::ReportInput {
        let zone = self.tax_year.zone();
        wit::input::ReportInput {
            tax_year: lower_tax_year(self),
            currency: self.currency.clone(),
            precision: self.precision,
            cost_methods: self
                .cost_methods
                .iter()
                .map(|method| method.as_str().to_owned())
                .collect(),
            options: self.options.iter().map(option).collect(),
            networks: self
                .networks
                .iter()
                .map(|network| lower_network(network, periods, zone))
                .collect(),
            license: lower_license(self),
            holdings: self
                .holdings
                .as_deref()
                .map(|snapshots| lower_holdings(snapshots, periods, zone)),
            balance_sheet: self
                .balance_sheet
                .as_ref()
                .map(|sheet| lower_balance_sheet(sheet, zone)),
            journal_entries: self.journal_entries.as_deref().map(|rows| {
                rows.iter()
                    .map(|row| lower_journal_row(row, zone))
                    .collect()
            }),
            lightning_pnl: self.lightning_pnl.as_deref().map(lower_lightning_pnl),
        }
    }

    #[doc = r" Lowers the header metadata and compact datasets for a streaming report plugin."]
    pub(crate) fn lower_header(
        &self,
        periods: Option<&HoldingPeriods>,
    ) -> wit::streaming::ReportHeader {
        let zone = self.tax_year.zone();
        wit::streaming::ReportHeader {
            tax_year: lower_tax_year(self),
            currency: self.currency.clone(),
            precision: self.precision,
            cost_methods: self
                .cost_methods
                .iter()
                .map(|method| method.as_str().to_owned())
                .collect(),
            options: self.options.iter().map(option).collect(),
            license: lower_license(self),
            holdings: self
                .holdings
                .as_deref()
                .map(|snapshots| lower_holdings(snapshots, periods, zone)),
            balance_sheet: self
                .balance_sheet
                .as_ref()
                .map(|sheet| lower_balance_sheet(sheet, zone)),
            lightning_pnl: self.lightning_pnl.as_deref().map(lower_lightning_pnl),
        }
    }
}

pub(crate) fn lower_network_summary(network: &ReportNetwork) -> wit::streaming::NetworkSummary {
    wit::streaming::NetworkSummary {
        network: network.network.clone(),
        status: status(network.status),
        fee_cost: network.fee_cost.to_string(),
        disallowed_loss: network.disallowed_loss.to_string(),
        rate_gap_disposals: network.rate_gap_disposals,
        provisional_disposals: network.provisional_disposals,
        history_gaps: network.history_gaps,
        opening_quantity_msat: network.opening_quantity_msat,
        opening_basis: basis(&network.opening_basis),
        acquired_quantity_msat: network.acquired_quantity_msat,
        acquired_basis: basis(&network.acquired_basis),
        closing_quantity_msat: network.closing_quantity_msat,
        closing_basis: basis(&network.closing_basis),
        unused_designations: network
            .unused_designations
            .iter()
            .map(lower_unused)
            .collect(),
    }
}

pub(crate) fn lower_journal_chunk(
    rows: &[super::ReportJournalRow],
    zone: Zone,
) -> Vec<wit::datasets::JournalEntryRow> {
    rows.iter()
        .map(|row| lower_journal_row(row, zone))
        .collect()
}

fn lower_network(
    network: &ReportNetwork,
    periods: Option<&HoldingPeriods>,
    zone: Zone,
) -> wit::input::NetworkGains {
    wit::input::NetworkGains {
        network: network.network.clone(),
        status: status(network.status),
        rows: network
            .rows
            .iter()
            .map(|row| lower_row(row, periods, zone))
            .collect(),
        fee_cost: network.fee_cost.to_string(),
        disallowed_loss: network.disallowed_loss.to_string(),
        rate_gap_disposals: network.rate_gap_disposals,
        provisional_disposals: network.provisional_disposals,
        history_gaps: network.history_gaps,
        opening_quantity_msat: network.opening_quantity_msat,
        opening_basis: basis(&network.opening_basis),
        acquired_quantity_msat: network.acquired_quantity_msat,
        acquired_basis: basis(&network.acquired_basis),
        closing_quantity_msat: network.closing_quantity_msat,
        closing_basis: basis(&network.closing_basis),
        unused_designations: network
            .unused_designations
            .iter()
            .map(lower_unused)
            .collect(),
    }
}

pub(crate) fn lower_row(
    row: &ReportRow,
    periods: Option<&HoldingPeriods>,
    zone: Zone,
) -> wit::input::GainRow {
    let date = |at: DateTime<Utc>| at.with_timezone(&zone).format("%Y-%m-%d").to_string();
    wit::input::GainRow {
        disposal_id: row.disposal_id.clone(),
        acquisition: row
            .acquisition
            .as_ref()
            .map(|acquisition| wit::input::Acquisition {
                id: acquisition.id.clone(),
                acquired_at: acquisition.acquired_at.timestamp(),
                acquired_date: date(acquisition.acquired_at),
                evidence: acquisition.evidence.clone(),
            }),
        quantity_msat: row.quantity_msat,
        disposed_at: row.disposed_at.timestamp(),
        disposed_date: date(row.disposed_at),
        leg: match row.leg {
            DisposalLeg::Principal => wit::Leg::Principal,
            DisposalLeg::Fee => wit::Leg::Fee,
        },
        proceeds: proceeds(&row.proceeds),
        cost_basis: basis(&row.cost_basis),
        gain: gain(row.gain),
        term: periods
            .zip(row.acquisition.as_ref())
            .map(|(periods, acquisition)| {
                let start = row.holding_period_start.unwrap_or(acquisition.acquired_at);
                periods.classify(start, row.disposed_at, &zone).to_string()
            }),
        matched_by: matched_by(row.matched_by),
        designated_at: row.designated_at.map(|at| at.timestamp()),
        status: row.status.clone(),
        settlement: match row.settlement {
            Settlement::Final => wit::input::Settlement::Final,
            Settlement::Provisional => wit::input::Settlement::Provisional,
        },
        connections: row
            .connections
            .iter()
            .map(|connection| wit::input::Connection {
                id: connection.id.clone(),
                label: connection.label.clone(),
            })
            .collect(),
        disallowed_loss: row.disallowed_loss.map(|amount| amount.to_string()),
        gross_proceeds: proceeds(&row.gross_proceeds),
        selling_expense: row.selling_expense.map(|amount| amount.to_string()),
        basis_adjustment: row.basis_adjustment.map(|amount| amount.to_string()),
        holding_period_start: row.holding_period_start.map(|at| at.timestamp()),
        holding_period_start_date: row.holding_period_start.map(date),
        treatment: treatment_str(row.treatment).to_owned(),
        grandfathered: row.grandfathered,
        activity_kind: row.activity_kind.clone(),
        note: row.note.clone(),
        rate_price: row.rate_price.clone(),
        rate_source: row.rate_source.clone(),
        portfolio: row
            .portfolio
            .as_ref()
            .map(|terms| wit::input::PortfolioCession {
                portfolio_value: terms
                    .portfolio_value
                    .map_or(wit::Amount::Unknown, |amount| {
                        wit::Amount::Known(amount.to_string())
                    }),
                pta_before: basis(&terms.pta_before),
                pta_after: basis(&terms.pta_after),
            }),
        cost_method: row.cost_method.as_str().to_owned(),
        disposal_evidence: row.disposal_evidence.clone(),
        tags: row.tags.clone(),
    }
}

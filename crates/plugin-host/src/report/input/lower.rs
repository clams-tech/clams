#![doc = r" Lowers a render request into `clams:report` one-shot or streaming inputs."]

use clams_ledger::{Amount, ReportStatus, Timestamp, Zone};
use clams_lots::{Basis, MatchedBy, Settlement};
use clams_reports::holding_period::HoldingPeriods;
use clams_reports::realized_gains::{DisposalLeg, ProceedsValue, SignedAmount, SignedGain};
use clams_reports::tax_year::TaxYear;

use super::super::wit;
use super::datasets::{
    lower_balance_sheet, lower_holdings, lower_journal_row, lower_lightning_pnl, lower_unused,
};
use super::{ReportHeader, ReportNetwork, ReportNetworkSummary, ReportRequest, ReportRow};
use crate::license::License;
use crate::manifest::{OptionValue, PluginOption};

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
        MatchedBy::Pool | _ => wit::input::MatchedBy::Pool,
    }
}

fn lower_tax_year(tax_year: TaxYear) -> wit::input::TaxYear {
    wit::input::TaxYear {
        year: tax_year.year(),
        first_day: tax_year.first_day().to_string(),
        last_day: tax_year.last_day().to_string(),
        start: tax_year.start().timestamp(),
        end: tax_year.end().timestamp(),
        time_zone: tax_year.zone().to_string(),
    }
}

fn lower_license(license: Option<&License>, now: i64) -> Option<wit::License> {
    license.map(|license| wit::License {
        message: license.message().to_vec(),
        signature: license.signature().to_vec(),
        now,
    })
}

impl ReportHeader {
    #[doc = r" Lowers header metadata and compact datasets for a streaming report session."]
    pub(crate) fn lower(&self, periods: Option<&HoldingPeriods>) -> wit::streaming::ReportHeader {
        let zone = self.tax_year.zone();
        wit::streaming::ReportHeader {
            tax_year: lower_tax_year(self.tax_year),
            currency: self.currency.clone(),
            precision: self.precision,
            cost_methods: self
                .cost_methods
                .iter()
                .map(|method| method.as_str().to_owned())
                .collect(),
            options: self.options.iter().map(option).collect(),
            license: lower_license(self.license.as_ref(), self.now),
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

impl ReportRequest {
    #[doc = r" Lowers the request into the one-shot WIT input, labelling each row from `periods`."]
    pub(crate) fn lower(&self, periods: Option<&HoldingPeriods>) -> wit::input::ReportInput {
        let zone = self.tax_year.zone();
        wit::input::ReportInput {
            tax_year: lower_tax_year(self.tax_year),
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
            license: lower_license(self.license.as_ref(), self.now),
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
}

pub(crate) fn lower_network_summary(
    network: &ReportNetworkSummary,
) -> wit::streaming::NetworkSummary {
    wit::streaming::NetworkSummary {
        network: network.network.clone(),
        status: status(network.status),
        fee_cost: network.fee_cost.to_string(),
        disallowed_loss: network.disallowed_loss.to_string(),
        rate_gap_disposals: network.rate_gap_disposals,
        provisional_disposals: network.provisional_disposals,
        history_gaps: network.history_gaps,
        asset: network.asset.clone(),
        quantity_precision: network.opening_quantity.precision(),
        opening_quantity: network.opening_quantity.to_string(),
        opening_basis: basis(&network.opening_basis),
        acquired_quantity: network.acquired_quantity.to_string(),
        acquired_basis: basis(&network.acquired_basis),
        closing_quantity: network.closing_quantity.to_string(),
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
        asset: network.asset.clone(),
        quantity_precision: network.opening_quantity.precision(),
        opening_quantity: network.opening_quantity.to_string(),
        opening_basis: basis(&network.opening_basis),
        acquired_quantity: network.acquired_quantity.to_string(),
        acquired_basis: basis(&network.acquired_basis),
        closing_quantity: network.closing_quantity.to_string(),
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
    let date = |at: Timestamp| zone.local_date(at).to_string();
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
        asset: row.asset.clone(),
        quantity: row.quantity.to_string(),
        quantity_precision: row.quantity.precision(),
        disposed_at: row.disposed_at.timestamp(),
        disposed_date: date(row.disposed_at),
        leg: match row.leg {
            DisposalLeg::Principal => wit::Leg::Principal,
            DisposalLeg::Fee | _ => wit::Leg::Fee,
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
        designated_at: row.designated_at.map(Timestamp::timestamp),
        status: row.status.clone(),
        settlement: match row.settlement {
            Settlement::Final => wit::input::Settlement::Final,
            Settlement::Provisional | _ => wit::input::Settlement::Provisional,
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
        holding_period_start: row.holding_period_start.map(Timestamp::timestamp),
        holding_period_start_date: row.holding_period_start.map(date),
        treatment: row.treatment.as_str().to_owned(),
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

fn signed(negative: bool, amount: Amount) -> wit::Amount {
    if negative {
        wit::Amount::Known(format!("-{amount}"))
    } else {
        wit::Amount::Known(amount.to_string())
    }
}

pub(super) fn proceeds(value: &ProceedsValue) -> wit::Amount {
    match value {
        ProceedsValue::Known(SignedAmount::NonNegative(amount)) => signed(false, *amount),
        ProceedsValue::Known(SignedAmount::Negative(amount)) => signed(true, *amount),
        ProceedsValue::Unknown { .. } => wit::Amount::Unknown,
    }
}

pub(super) fn basis(value: &Basis) -> wit::Amount {
    match value {
        Basis::Known(amount) => signed(false, *amount),
        Basis::Unknown { .. } => wit::Amount::Unknown,
    }
}

pub(super) fn gain(value: Option<SignedGain>) -> wit::Amount {
    match value {
        Some(SignedGain::Gain(amount)) => signed(false, amount),
        Some(SignedGain::Loss(amount)) => signed(true, amount),
        None => wit::Amount::Unknown,
    }
}

pub(super) const fn status(status: ReportStatus) -> wit::ReportStatus {
    match status {
        ReportStatus::Complete => wit::ReportStatus::Complete,
        ReportStatus::Incomplete => wit::ReportStatus::Incomplete,
        ReportStatus::Unknown | _ => wit::ReportStatus::Unknown,
    }
}

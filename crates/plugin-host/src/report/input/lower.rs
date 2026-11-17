#![doc = r" Lowers a render request into the `clams:report@1.0.0` input."]

use clams_ledger::{DateTime, Utc};
use clams_lots::{MatchedBy, Settlement};
use clams_reports::holding_period::HoldingPeriods;
use clams_reports::realized_gains::DisposalLeg;

use super::super::wit;
use super::{ReportRequest, ReportRow, basis, gain, proceeds, status};
use crate::manifest::{OptionValue, PluginOption};

fn option(option: &PluginOption) -> wit::input::PluginOption {
    wit::input::PluginOption {
        name: option.name.clone(),
        value: match &option.value {
            OptionValue::Text(text) => wit::input::OptionValue::Text(text.clone()),
            OptionValue::TextList(items) => wit::input::OptionValue::TextList(items.clone()),
            OptionValue::Flag(flag) => wit::input::OptionValue::Flag(*flag),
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

impl ReportRequest {
    #[doc = r" Lowers the request into the WIT input, labelling each row from `periods`."]
    pub(crate) fn lower(&self, periods: Option<&HoldingPeriods>) -> wit::input::ReportInput {
        let zone = self.tax_year.zone();
        let date = |at: DateTime<Utc>| at.with_timezone(&zone).format("%Y-%m-%d").to_string();
        let row = |row: &ReportRow| wit::input::GainRow {
            disposal_id: row.disposal_id.clone(),
            acquisition: row
                .acquisition
                .as_ref()
                .map(|acquisition| wit::input::Acquisition {
                    id: acquisition.id.clone(),
                    acquired_at: acquisition.acquired_at.timestamp(),
                    acquired_date: date(acquisition.acquired_at),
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
                    periods
                        .classify(acquisition.acquired_at, row.disposed_at, &zone)
                        .to_string()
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
        };
        wit::input::ReportInput {
            tax_year: wit::input::TaxYear {
                year: self.tax_year.year(),
                first_day: self.tax_year.first_day().format("%Y-%m-%d").to_string(),
                last_day: self.tax_year.last_day().format("%Y-%m-%d").to_string(),
                start: self.tax_year.start().timestamp(),
                end: self.tax_year.end().timestamp(),
                time_zone: zone.to_string(),
            },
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
                .map(|network| wit::input::NetworkGains {
                    network: network.network.clone(),
                    status: status(network.status),
                    rows: network.rows.iter().map(row).collect(),
                })
                .collect(),
            license: self.license.as_ref().map(|license| wit::License {
                message: license.message().to_vec(),
                signature: license.signature().to_vec(),
                now: self.now,
            }),
        }
    }
}

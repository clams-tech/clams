#![doc = "CSV records for displayed history samples and exact quantities."]

use std::io::Write;

use clams_ledger::{Timestamp, balances::JournalCoverage};
use serde::Serialize;

use super::BalanceHistoryCsvError;
use crate::balance_history::BalanceHistorySample;

#[derive(Default, Serialize)]
pub(super) struct Record<'a> {
    #[serde(rename = "record_type")]
    pub kind: &'static str,
    pub network: &'a str,
    pub cutoff_utc: Option<String>,
    pub status: Option<&'static str>,
    pub coverage: Option<&'static str>,
    pub account_key: Option<&'a str>,
    pub account_label: Option<&'a str>,
    pub asset_code: Option<&'a str>,
    pub unit: Option<&'a str>,
    pub view: Option<&'static str>,
    pub connection_id: Option<String>,
    pub connection_label: Option<&'a str>,
    pub instrument_kind: Option<&'static str>,
    pub instrument_id: Option<String>,
    pub instrument_label: Option<&'a str>,
    pub movement_debits: Option<String>,
    pub movement_credits: Option<String>,
    pub observed_side: Option<&'static str>,
    pub observed_amount: Option<String>,
    pub closing_side: Option<&'static str>,
    pub closing_amount: Option<String>,
}

pub(super) fn write(
    csv: &mut csv::Writer<&mut dyn Write>,
    record: Record<'_>,
) -> Result<(), BalanceHistoryCsvError> {
    csv.serialize(record)
        .map_err(|error| BalanceHistoryCsvError::Encode(error.to_string()))
}

pub(super) fn base<'a>(network: &'a str, sample: &'a BalanceHistorySample) -> Record<'a> {
    Record {
        network,
        cutoff_utc: Some(timestamp(sample.as_of())),
        status: Some(sample.status().as_str()),
        coverage: Some(coverage(sample.coverage())),
        ..Record::default()
    }
}

pub(super) fn sample<'a>(network: &'a str, sample: &'a BalanceHistorySample) -> Record<'a> {
    Record {
        kind: "sample",
        ..base(network, sample)
    }
}

pub(super) fn timestamp(value: Timestamp) -> String {
    value.to_rfc3339_utc()
}

fn coverage(value: JournalCoverage) -> &'static str {
    value.as_str()
}

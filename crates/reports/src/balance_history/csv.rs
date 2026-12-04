#![doc = "CSV encoding of finalized network balance histories with exact accounting quantities."]

mod records;
mod rows;

use std::io::{self, Write};

use thiserror::Error;

use super::BalanceHistorySample;

#[doc = "One caller-finalized network section borrowed without cloning its projected rows."]
#[derive(Debug, Clone, Copy)]
pub struct BalanceHistoryCsvNetwork<'a> {
    #[doc = "Source network supplied by the application owner."]
    pub network: &'a str,
    #[doc = "Samples from successfully finished projectors, in cutoff order."]
    pub samples: &'a [BalanceHistorySample],
}

const HEADERS: [&str; 21] = [
    "record_type",
    "network",
    "cutoff_utc",
    "status",
    "coverage",
    "account_key",
    "account_label",
    "asset_code",
    "unit",
    "view",
    "connection_id",
    "connection_label",
    "instrument_kind",
    "instrument_id",
    "instrument_label",
    "movement_debits",
    "movement_credits",
    "observed_side",
    "observed_amount",
    "closing_side",
    "closing_amount",
];

#[doc = "CSV encoding or supplied output failure, preserving its original cause."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum BalanceHistoryCsvError {
    #[doc = "A CSV record could not be encoded or written."]
    #[error("could not encode balance-history CSV: {0}")]
    Encode(String),
    #[doc = "The supplied output could not be flushed."]
    #[error("could not flush balance-history CSV")]
    Flush(#[source] io::Error),
}

#[doc = "Writes one CRLF CSV with sample and account records."]
#[doc = ""]
#[doc = "Callers supply finalized samples in deterministic order."]
#[doc = "Empty samples and unavailable absolute closings stay explicit."]
#[doc = "direct and subtree views overlap and are never added. Timestamps use ISO 8601 UTC,"]
#[doc = "including extended years; amounts retain their exact declared decimal scale."]
#[doc = "Labels remain raw interchange data without spreadsheet-formula rewriting."]
#[doc = ""]
#[doc = "The caller must bound materialized inputs and supply a bounded unpublished output."]
#[doc = "A later encoding or flush failure can leave a prefix in that output; publish only"]
#[doc = "after success. This encoder does not establish finalization or source completeness."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns the original CSV/write or flush failure without changing input facts."]
pub fn write_balance_history_csv(
    networks: &[BalanceHistoryCsvNetwork<'_>],
    output: &mut dyn Write,
) -> Result<(), BalanceHistoryCsvError> {
    let mut csv = csv::WriterBuilder::new()
        .has_headers(false)
        .terminator(csv::Terminator::CRLF)
        .from_writer(output);
    csv.write_record(HEADERS)
        .map_err(|error| BalanceHistoryCsvError::Encode(error.to_string()))?;
    for network in networks {
        for sample in network.samples {
            records::write(&mut csv, records::sample(network.network, sample))?;
            rows::write_accounts(&mut csv, network.network, sample)?;
        }
    }
    csv.flush().map_err(BalanceHistoryCsvError::Flush)
}

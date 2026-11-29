#![doc = "Runs realized gains with automatic assets, bounded display and explicit CSV destinations."]

mod document;
mod render;

use clams_engine::{RealizedGainsCsvRequest, RealizedGainsRequest};
use clams_reports::realized_gains::{GainsLimits, GainsRange};
use clams_storage_sqlite::api::journal::JournalReadLimits;

use super::output_file::Destination;
use crate::{args::report::RealizedGainsArgs, storage::CliResult};

const MAX_ROWS_PER_DISPOSAL: usize = 100_000;
const MAX_COVERAGE_ISSUES: usize = 10_000;
const MAX_DISPOSALS: u64 = 1_000_000;
const MAX_TOTAL_ROWS: u64 = 4_000_000;

pub(super) fn run(args: &RealizedGainsArgs, json_output: bool) -> CliResult<String> {
    let zone = args
        .policy
        .tz
        .as_deref()
        .map(super::history::timezone)
        .transpose()?;
    let range = GainsRange::try_new(
        crate::time_input::parse_optional("--from", args.from.as_deref(), zone)?,
        crate::time_input::parse_optional("--to", args.to.as_deref(), zone)?,
    )?;
    let mut engine = crate::book::open()?;
    let policy =
        super::gains_policy::effective(&engine.read()?.settings()?, args.method, &args.policy)?;
    let request = RealizedGainsRequest {
        fiat: crate::setup::reporting_fiat(&engine.read()?, args.fiat.as_deref())?,
        policy,
        network: args.network.clone(),
        read_limits: JournalReadLimits::default(),
        range,
        limits: GainsLimits::try_new(
            MAX_ROWS_PER_DISPOSAL,
            MAX_COVERAGE_ISSUES,
            MAX_DISPOSALS,
            MAX_TOTAL_ROWS,
        )?,
    };
    let destination = super::output_file::destination(&args.output)?;
    if let Some(Destination::Csv(output)) = destination {
        let target = crate::presentation::OutputTarget::prepare(output)?;
        let receipt = engine.write_realized_gains_csv(&RealizedGainsCsvRequest {
            report: request,
            destination: target.path().to_path_buf(),
            operation_id: clams_ledger::Uuid::new_v4(),
            max_csv_bytes: crate::limits::MAX_REPORT_FILE_BYTES,
        })?;
        let destination = target.commit()?;
        return render::csv_receipt(&receipt, &destination, json_output);
    }
    let read = engine.read()?;
    let receipts = read.realized_gains(&request)?;
    if let Some(Destination::Pdf { path, paper }) = destination {
        return super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.realized-gains-pdf.v1",
            json_output,
            document::TITLE,
            document::sections(&receipts, args.btc_unit)?,
        );
    }
    if json_output {
        render::bounded_document(&receipts)
    } else {
        super::document::text(
            document::TITLE,
            document::sections(&receipts, args.btc_unit)?,
        )
    }
}

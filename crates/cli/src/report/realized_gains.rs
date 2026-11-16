#![doc = "Runs realized gains with automatic assets, bounded display and explicit CSV destinations."]

mod pdf;
mod render;

use std::io::Write as _;

use clams_engine::{
    LocalEngine, LocalEngineFactory, RealizedGainsCsvRequest, RealizedGainsRequest,
};
use clams_reports::realized_gains::{GainsLimits, GainsRange};
use clams_storage_sqlite::api::journal::JournalReadLimits;
use serde_json::json;

use super::bounded::{BoundedOutput, MAX_CLI_OUTPUT_BYTES, bounded_render};
use super::journal_entries::parse_bound;
use super::output_file::Destination;
use crate::{args::report::RealizedGainsArgs, storage::CliResult};

const MAX_ROWS_PER_DISPOSAL: usize = 100_000;
const MAX_COVERAGE_ISSUES: usize = 10_000;
const MAX_DISPOSALS: u64 = 1_000_000;
const MAX_TOTAL_ROWS: u64 = 4_000_000;

#[derive(Debug)]
struct MissingBook(clams_engine::EngineError);

impl std::fmt::Display for MissingBook {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{}; run clams-cli setup with the same --root, then journals process",
            self.0
        )
    }
}

impl std::error::Error for MissingBook {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

pub(super) fn run(args: &RealizedGainsArgs, json_output: bool) -> CliResult<String> {
    let range = GainsRange::try_new(
        parse_bound("--from", args.from.as_deref())?,
        parse_bound("--to", args.to.as_deref())?,
    )?;
    let mut engine =
        match LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default()) {
            Ok(engine) => engine,
            Err(error @ clams_engine::EngineError::Root(clams_engine::RootError::Missing(_))) => {
                return Err(MissingBook(error).into());
            }
            Err(error) => return Err(error.into()),
        };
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
            pdf::TITLE,
            pdf::sections(&receipts)?,
        );
    }
    if json_output {
        let networks = receipts
            .iter()
            .map(render::receipt_json)
            .collect::<Result<Vec<_>, _>>()?;
        bounded_render(&json!({"schema": "clams.realized-gains.v1", "networks": networks}))
    } else {
        let mut output = BoundedOutput::new(MAX_CLI_OUTPUT_BYTES);
        for receipt in &receipts {
            writeln!(
                output,
                "Network: {}\n{}",
                receipt.network,
                render::table_text(receipt)?
            )?;
        }
        output.finish()
    }
}

#![doc = "Runs finalized calendar balance histories through one accepted read snapshot."]

mod human;
mod json;

use clams_engine::{
    CancellationToken, LocalEngine, LocalEngineFactory,
    balance_history::{BalanceHistoryReadError, BalanceHistoryReceipt, BalanceHistoryRequest},
};

use clams_reports::{
    account_balances::{AccountBalanceMetadata, PostingSelection},
    balance_history::{
        AccountSelection, BalanceHistoryCsvNetwork, BalanceHistoryOptions, CalendarError,
        write_balance_history_csv,
    },
};
use clams_storage_sqlite::api::journal::JournalReadLimits;

use super::{catalogue, journal_entries::parse_bound};
use crate::{args::report::BalanceHistoryArgs, storage::CliResult};

pub(super) fn run(
    args: &BalanceHistoryArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let mut request = request(args)?;
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    request.postings = super::postings::selection(&args.postings, &engine, &read)?;
    request.options.selection = request
        .postings
        .account
        .map_or(AccountSelection::All, AccountSelection::Subtree);
    let prepared = read
        .prepare_balance_history(&request, cancellation)
        .map_err(read_error)?;
    let catalogue = prepared.generation_report_metadata().map_err(read_error)?;
    let chart = crate::chart::persisted_chart_with_history(&read, &catalogue.account_definitions)?;
    let assets = catalogue::assets(&catalogue)?;
    let metadata = AccountBalanceMetadata::try_new(
        assets.clone(),
        catalogue::connections(&catalogue, false)?,
    )?;
    let receipt = prepared
        .calculate(&chart, &metadata, cancellation)
        .map_err(read_error)?;
    if let Some(output) = &args.output {
        csv(&read, output, &receipt, json_output)
    } else if json_output {
        json::render(&receipt, &request, &assets)
    } else {
        human::render(&receipt, &request)
    }
}

fn request(args: &BalanceHistoryArgs) -> CliResult<BalanceHistoryRequest> {
    Ok(BalanceHistoryRequest {
        from: parse_bound("--from", Some(&args.from))?.ok_or("--from is required")?,
        to: parse_bound("--to", Some(&args.to))?.ok_or("--to is required")?,
        timezone: super::history::timezone(&args.tz)?,
        interval: args.interval.into(),
        options: BalanceHistoryOptions {
            selection: AccountSelection::All,
            account_options: super::account_options(false),
        },
        postings: PostingSelection::default(),
        read_limits: JournalReadLimits::default(),
    })
}

fn read_error(error: BalanceHistoryReadError) -> Box<dyn std::error::Error> {
    if matches!(
        error,
        BalanceHistoryReadError::Calendar(CalendarError::SampleLimitExceeded { .. })
    ) {
        crate::failure::context(
            "balance history exceeds 10,000 calendar samples; reduce the range or use a coarser interval",
        )(error)
    } else {
        Box::new(error)
    }
}

fn csv(
    read: &clams_engine::EngineRead<'_>,
    output: &std::path::Path,
    receipt: &BalanceHistoryReceipt,
    json_output: bool,
) -> CliResult<String> {
    let networks = receipt
        .networks
        .iter()
        .map(|network| BalanceHistoryCsvNetwork {
            network: &network.network,
            samples: &network.samples,
        })
        .collect::<Vec<_>>();
    super::csv_export::export(
        read,
        output,
        "clams.balance-history-csv.v1",
        json_output,
        |writer| write_balance_history_csv(&networks, writer).map_err(std::io::Error::other),
    )
}

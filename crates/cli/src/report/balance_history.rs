#![doc = "Runs finalized calendar balance histories through one accepted read snapshot."]

mod document;
mod json;

use clams_engine::{
    CancellationToken,
    balance_history::{BalanceHistoryReadError, BalanceHistoryReceipt, BalanceHistoryRequest},
};

use clams_reports::{
    account_balances::PostingSelection,
    balance_history::{
        AccountSelection, BalanceHistoryCsvNetwork, BalanceHistoryOptions, CalendarError,
        write_balance_history_csv,
    },
};
use clams_storage_sqlite::api::journal::JournalReadLimits;

use super::catalogue;
use super::output_file::Destination;
use crate::{args::report::BalanceHistoryArgs, storage::CliResult};

pub(super) fn run(
    args: &BalanceHistoryArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let timezone = super::history::timezone(&args.tz)?;
    let parsed_from =
        crate::time_input::parse_optional("--from", args.from.as_deref(), Some(timezone))?;
    let parsed_to = crate::time_input::parse_optional("--to", args.to.as_deref(), Some(timezone))?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let (from, to) = super::history::resolve_range(&read, parsed_from, parsed_to)?;
    let mut request = request(args, from, to, timezone);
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
    let metadata = catalogue::balance_metadata(&catalogue, &assets, args.by)?;
    let receipt = prepared
        .calculate(&chart, &metadata, cancellation)
        .map_err(read_error)?;
    let display = document::DisplayOptions {
        detail: args.detail,
        btc_unit: args.btc_unit,
    };
    match super::output_file::destination(&args.output)? {
        Some(Destination::Csv(output)) => csv(&read, output, &receipt, json_output),
        Some(Destination::Pdf { path, paper }) => super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.balance-history-pdf.v1",
            json_output,
            document::TITLE,
            document::sections(&receipt, &request, display)?,
        ),
        None => display_report(&receipt, &request, &assets, display, json_output),
    }
}

fn display_report(
    receipt: &BalanceHistoryReceipt,
    request: &BalanceHistoryRequest,
    assets: &[clams_reports::AssetMetadata],
    display: document::DisplayOptions,
    json_output: bool,
) -> CliResult<String> {
    if json_output {
        json::render(receipt, request, assets)
    } else {
        super::document::text(
            document::TITLE,
            document::sections(receipt, request, display)?,
        )
    }
}

fn request(
    args: &BalanceHistoryArgs,
    from: clams_ledger::DateTime<clams_ledger::Utc>,
    to: clams_ledger::DateTime<clams_ledger::Utc>,
    timezone: clams_ledger::Zone,
) -> BalanceHistoryRequest {
    BalanceHistoryRequest {
        from,
        to,
        timezone,
        interval: args.interval.into(),
        options: BalanceHistoryOptions {
            selection: AccountSelection::All,
            account_options: super::account_options(args.by),
        },
        postings: PostingSelection::default(),
        read_limits: JournalReadLimits::default(),
    }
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
    super::output_file::csv(
        read,
        output,
        "clams.balance-history-csv.v1",
        json_output,
        |writer| write_balance_history_csv(&networks, writer).map_err(std::io::Error::other),
    )
}

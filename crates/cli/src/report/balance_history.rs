#![doc = "Runs finalized calendar balance histories through one accepted read snapshot."]

mod document;
mod json;

use clams_engine::{
    CancellationToken,
    api::journal::JournalReadLimits,
    balance_history::{BalanceHistoryReadError, BalanceHistoryReceipt, BalanceHistoryRequest},
};

use clams_reports::balance_history::{
    AccountSelection, BalanceHistoryCsvNetwork, BalanceHistoryOptions, CalendarError,
    write_balance_history_csv,
};

use super::{
    catalogue,
    lots::report_networks,
    output_file::Destination,
    pagination::{DEFAULT_SERIES_LIMIT, PageWindow},
};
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
    let fiats = super::fiat::parse_or_configured(&read, &args.fiat)?;
    let (from, to) = super::history::resolve_range(&read, parsed_from, parsed_to)?;
    let mut request = request(args, from, to, timezone);
    let postings = super::postings::selection(&args.postings, &engine, &read)?;
    request.options.selection = postings
        .account
        .map_or(AccountSelection::All, AccountSelection::Subtree);
    request = request.with_postings(postings);
    let prepared = read
        .prepare_balance_history(&request, cancellation)
        .map_err(read_error)?;
    let catalogue = prepared.generation_report_metadata().map_err(read_error)?;
    let chart = crate::chart::persisted_chart_with_history(&read, &catalogue.account_definitions)?;
    let assets = catalogue::assets(&catalogue)?;
    let metadata = catalogue::balance_metadata(&catalogue, &assets, args.by)?;
    let mut receipt = prepared
        .calculate(&chart, &metadata, cancellation)
        .map_err(read_error)?;
    if let Some(selected) = args.network.as_deref() {
        let allowed = report_networks(&read, Some(selected))?;
        receipt
            .networks
            .retain(|network| allowed.iter().any(|name| name == &network.network));
    }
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
            document::sections(&read, &receipt, &request, &fiats, display)?,
        ),
        None => display_report(&DisplayArgs {
            read: &read,
            receipt: &receipt,
            request: &request,
            assets: &assets,
            fiats: &fiats,
            args,
            display,
            json_output,
        }),
    }
}

struct DisplayArgs<'a> {
    read: &'a clams_engine::EngineRead<'a>,
    receipt: &'a BalanceHistoryReceipt,
    request: &'a BalanceHistoryRequest,
    assets: &'a [clams_reports::AssetMetadata],
    fiats: &'a [clams_rates::FiatCode],
    args: &'a BalanceHistoryArgs,
    display: document::DisplayOptions,
    json_output: bool,
}

fn display_report(ctx: &DisplayArgs<'_>) -> CliResult<String> {
    let window = PageWindow::decode(
        "balance history",
        ctx.receipt.generation.generation.0,
        ctx.receipt.root_revision.0,
        ctx.args.limit,
        Some(DEFAULT_SERIES_LIMIT),
        ctx.args.cursor.as_deref(),
    )?;
    let max_samples = ctx
        .receipt
        .networks
        .iter()
        .map(|network| network.samples.len())
        .max()
        .unwrap_or(0);
    let next = window.next_cursor(
        "balance history",
        ctx.receipt.generation.generation.0,
        ctx.receipt.root_revision.0,
        max_samples,
    )?;
    let render_req = json::RenderRequest {
        read: ctx.read,
        receipt: ctx.receipt,
        request: ctx.request,
        assets: ctx.assets,
        fiats: ctx.fiats,
        view: ctx.args.view,
        consolidate: ctx.args.consolidate,
        window,
        next: next.as_deref(),
    };
    if ctx.json_output {
        json::render(&render_req)
    } else if crate::presentation::plain() {
        let rendered = json::render(&render_req)?;
        let value: serde_json::Value = serde_json::from_str(&rendered)?;
        Ok(crate::presentation::plain_record(&value))
    } else {
        let mut text = super::document::text(
            document::TITLE,
            document::sections(ctx.read, ctx.receipt, ctx.request, ctx.fiats, ctx.display)?,
        )?;
        if let Some(cursor) = next.as_deref() {
            crate::presentation::push_continuation(&mut text, cursor);
        }
        Ok(text)
    }
}

fn request(
    args: &BalanceHistoryArgs,
    from: clams_ledger::Timestamp,
    to: clams_ledger::Timestamp,
    timezone: clams_ledger::Zone,
) -> BalanceHistoryRequest {
    BalanceHistoryRequest::new(
        from,
        to,
        timezone,
        args.interval.into(),
        BalanceHistoryOptions::new(AccountSelection::All, super::account_options(args.by)),
    )
    .with_read_limits(JournalReadLimits::default())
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

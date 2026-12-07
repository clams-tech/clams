#![doc = "Runs bounded Bitcoin portfolio samples for separate networks in one offline read."]

mod breakdown;
mod csv;
mod document;
mod json;
mod selection;

use clams_engine::{
    CancellationToken, EngineRead, LotsError, PortfolioHistoryReceipt, PortfolioHistoryRequest,
    api::journal::JournalReadLimits,
};
use clams_rates::FiatCode;
use clams_reports::balance_history::CalendarError;

use super::{
    history,
    lots::report_networks,
    output_file::Destination,
    pagination::{DEFAULT_SERIES_LIMIT, PageWindow},
};
use crate::{args::report::PortfolioHistoryArgs, storage::CliResult};

pub(super) struct CurrencySeries {
    pub fiat: FiatCode,
    pub receipts: Vec<PortfolioHistoryReceipt>,
}

pub(super) fn run(
    args: &PortfolioHistoryArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let timezone = history::timezone(&args.tz)?;
    let parsed_from =
        crate::time_input::parse_optional("--from", args.from.as_deref(), Some(timezone))?;
    let parsed_to = crate::time_input::parse_optional("--to", args.to.as_deref(), Some(timezone))?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let fiats = super::fiat::parse_or_default(&read, &args.fiat)?;
    let primary_fiat = fiats
        .first()
        .ok_or("at least one fiat currency is required")?;
    let base_request = request(args, &read, primary_fiat, parsed_from, parsed_to, timezone)?;
    let networks = report_networks(&read, args.selection.network.as_deref())?;
    let destination = super::output_file::destination(&args.output)?;
    let active_fiats: &[FiatCode] = if matches!(destination, Some(Destination::Csv(_))) {
        fiats.get(..1).unwrap_or(&fiats)
    } else {
        &fiats
    };
    let mut series: Vec<CurrencySeries> = active_fiats
        .iter()
        .map(|fiat| CurrencySeries {
            fiat: fiat.clone(),
            receipts: Vec::with_capacity(networks.len()),
        })
        .collect();
    for network in &networks {
        let mut selected = base_request.clone();
        selected.network = Some(network.clone());
        let receipts = read
            .portfolio_history_multi(&selected, active_fiats, cancellation)
            .map_err(read_error)?;
        for (entry, receipt) in series.iter_mut().zip(receipts) {
            entry.receipts.push(receipt);
        }
    }
    let breakdowns = match args.by {
        Some(by) => Some(breakdown::compute(&breakdown::BreakdownRequest {
            read: &read,
            from: base_request.from,
            to: base_request.to,
            timezone,
            interval: args.interval,
            by,
            fiats: active_fiats,
            allowed_networks: &networks,
            cancellation,
        })?),
        None => None,
    };
    let primary = &series
        .first()
        .ok_or("at least one fiat currency is required")?
        .receipts;
    match destination {
        Some(Destination::Csv(output)) => {
            let records = csv::records(primary);
            super::output_file::csv(
                &read,
                output,
                "clams.portfolio-history-csv.v1",
                json_output,
                |writer| clams_engine::report_file::write_csv_records(writer, records),
            )
        }
        Some(Destination::Pdf { path, paper }) => super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.portfolio-history-pdf.v1",
            json_output,
            document::TITLE,
            document::sections(&series, &base_request, args, breakdowns.as_ref())?,
        ),
        None => display_report(
            &series,
            &base_request,
            args,
            breakdowns.as_ref(),
            json_output,
        ),
    }
}

fn display_report(
    series: &[CurrencySeries],
    request: &PortfolioHistoryRequest,
    args: &PortfolioHistoryArgs,
    breakdowns: Option<&breakdown::BreakdownMap>,
    json_output: bool,
) -> CliResult<String> {
    let primary = &series
        .first()
        .ok_or("at least one fiat currency is required")?
        .receipts;
    let (generation, root_revision) = primary.first().map_or((0, 0), |receipt| {
        (receipt.generation.generation.0, receipt.root_revision.0)
    });
    let window = PageWindow::decode(
        "portfolio history",
        generation,
        root_revision,
        args.limit,
        Some(DEFAULT_SERIES_LIMIT),
        args.cursor.as_deref(),
    )?;
    let max_samples = primary
        .iter()
        .map(|receipt| receipt.report.samples.len())
        .max()
        .unwrap_or(0);
    let next = window.next_cursor("portfolio history", generation, root_revision, max_samples)?;
    let render_req = json::RenderRequest {
        series,
        request,
        args,
        breakdowns,
        window,
        next: next.as_deref(),
    };
    if json_output {
        json::render(&render_req)
    } else if crate::presentation::plain() {
        let rendered = json::render(&render_req)?;
        let value: serde_json::Value = serde_json::from_str(&rendered)?;
        Ok(crate::presentation::plain_record(&value))
    } else {
        let mut text = super::document::text(
            document::TITLE,
            document::sections(series, request, args, breakdowns)?,
        )?;
        if let Some(cursor) = next.as_deref() {
            crate::presentation::push_continuation(&mut text, cursor);
        }
        Ok(text)
    }
}

fn request(
    args: &PortfolioHistoryArgs,
    read: &EngineRead<'_>,
    fiat: &FiatCode,
    parsed_from: Option<clams_ledger::Timestamp>,
    parsed_to: Option<clams_ledger::Timestamp>,
    timezone: clams_ledger::Zone,
) -> CliResult<PortfolioHistoryRequest> {
    let policy_args = args
        .selection
        .rules
        .clone()
        .into_policy_args(args.selection.method, Some(args.tz.clone()));
    let policy =
        super::gains_policy::effective(&read.settings()?, args.selection.method, &policy_args)?;
    let (from, to) = history::resolve_range(read, parsed_from, parsed_to)?;
    Ok(PortfolioHistoryRequest::new(
        fiat.clone(),
        policy,
        from,
        to,
        timezone,
        args.interval.into(),
        history::MAX_HISTORY_SAMPLES,
    )
    .with_read_limits(JournalReadLimits::default()))
}

fn read_error(error: LotsError) -> Box<dyn std::error::Error> {
    if matches!(
        error,
        LotsError::Calendar(CalendarError::SampleLimitExceeded { .. })
    ) {
        crate::failure::context(
            "portfolio history exceeds 10,000 calendar samples; reduce the range or use a coarser interval",
        )(error)
    } else {
        Box::new(error)
    }
}

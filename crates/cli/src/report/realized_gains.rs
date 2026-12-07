#![doc = "Runs realized gains with automatic assets, bounded display and explicit CSV destinations."]

mod document;
mod render;
mod rows;

use clams_engine::{
    CancellationToken, RealizedGainsCsvRequest, RealizedGainsRequest,
    api::journal::JournalReadLimits,
};
use clams_reports::realized_gains::{GainsLimits, GainsRange};

use super::{output_file::Destination, pagination::PageWindow};
use crate::{args::report::RealizedGainsArgs, storage::CliResult};

const MAX_ROWS_PER_DISPOSAL: usize = 100_000;
const MAX_COVERAGE_ISSUES: usize = 10_000;
const MAX_DISPOSALS: u64 = 1_000_000;
const MAX_TOTAL_ROWS: u64 = 4_000_000;

pub(super) fn run(
    args: &RealizedGainsArgs,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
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
    let limits = GainsLimits::try_new(
        MAX_ROWS_PER_DISPOSAL,
        MAX_COVERAGE_ISSUES,
        MAX_DISPOSALS,
        MAX_TOTAL_ROWS,
    )?;
    let fiats = super::fiat::parse_or_default(&engine.read()?, &args.fiat)?;
    let primary_fiat = fiats
        .first()
        .cloned()
        .ok_or("at least one fiat currency is required")?;
    let request = RealizedGainsRequest::new(primary_fiat, policy.clone(), range, limits)
        .with_network(args.network.clone())
        .with_read_limits(JournalReadLimits::default());
    let destination = super::output_file::destination(&args.output)?;
    if let Some(Destination::Csv(output)) = destination {
        return write_csv(&mut engine, request, output, json_output, cancellation);
    }
    let read = engine.read()?;
    let mut by_fiat = Vec::with_capacity(fiats.len());
    for fiat in &fiats {
        let req = RealizedGainsRequest::new(fiat.clone(), policy.clone(), range, limits)
            .with_network(args.network.clone())
            .with_read_limits(JournalReadLimits::default());
        by_fiat.push(read.realized_gains(&req, cancellation)?);
    }
    let receipts = by_fiat
        .first()
        .ok_or("at least one fiat currency is required")?;
    if let Some(Destination::Pdf { path, paper }) = destination {
        return super::output_file::pdf(
            &read,
            path,
            paper,
            "clams.realized-gains-pdf.v1",
            json_output,
            document::TITLE,
            document::sections(receipts, args.btc_unit, document::RowDisplay::All)?,
        );
    }
    render_display(&read, &by_fiat, receipts, args, json_output)
}

fn write_csv(
    engine: &mut clams_engine::Engine,
    request: RealizedGainsRequest,
    output: &std::path::Path,
    json_output: bool,
    cancellation: &CancellationToken,
) -> CliResult<String> {
    let target = crate::presentation::OutputTarget::prepare(output)?;
    let csv_request = RealizedGainsCsvRequest::new(
        request,
        target.path().to_path_buf(),
        uuid::Uuid::new_v4(),
        crate::limits::MAX_STREAMING_CSV_BYTES,
    );
    let receipt = engine.write_realized_gains_csv(&csv_request, cancellation)?;
    let destination = target.commit()?;
    render::csv_receipt(&receipt, &destination, json_output)
}

fn render_display(
    read: &clams_engine::EngineRead<'_>,
    by_fiat: &[Vec<clams_engine::RealizedGainsReceipt>],
    receipts: &[clams_engine::RealizedGainsReceipt],
    args: &RealizedGainsArgs,
    json_output: bool,
) -> CliResult<String> {
    let (generation, root_revision) = receipts.first().map_or((0, 0), |receipt| {
        (receipt.generation.generation.0, receipt.root_revision.0)
    });
    let window = PageWindow::decode(
        "realized gains",
        generation,
        root_revision,
        args.limit,
        Some(super::pagination::DEFAULT_ROWS_LIMIT),
        args.cursor.as_deref(),
    )?;
    let max_rows = receipts
        .iter()
        .map(|receipt| receipt.rows().len())
        .max()
        .unwrap_or(0);
    let next = if args.summary_only {
        None
    } else {
        window.next_cursor("realized gains", generation, root_revision, max_rows)?
    };
    if json_output || crate::presentation::plain() {
        return render_machine(&GainsMachineArgs {
            read,
            by_fiat,
            receipts,
            summary_only: args.summary_only,
            consolidate: args.consolidate,
            window,
            next: next.as_deref(),
            json_output,
        });
    }
    let display = if args.summary_only {
        document::RowDisplay::SummaryOnly
    } else {
        document::RowDisplay::Page(window)
    };
    let mut sections = Vec::new();
    for set in by_fiat {
        sections.extend(document::sections(set, args.btc_unit, display)?);
    }
    let mut text = super::document::text(document::TITLE, sections)?;
    if let Some(cursor) = next.as_deref() {
        crate::presentation::push_continuation(&mut text, cursor);
    }
    Ok(text)
}

struct GainsMachineArgs<'a> {
    read: &'a clams_engine::EngineRead<'a>,
    by_fiat: &'a [Vec<clams_engine::RealizedGainsReceipt>],
    receipts: &'a [clams_engine::RealizedGainsReceipt],
    summary_only: bool,
    consolidate: bool,
    window: PageWindow,
    next: Option<&'a str>,
    json_output: bool,
}

fn render_machine(args: &GainsMachineArgs<'_>) -> CliResult<String> {
    let rendered = if args.by_fiat.len() == 1 && !args.consolidate {
        render::bounded_document(
            args.read,
            args.receipts,
            args.summary_only,
            args.window,
            args.next,
        )?
    } else {
        let mut primary_val: serde_json::Value = serde_json::from_str(&render::bounded_document(
            args.read,
            args.receipts,
            args.summary_only,
            args.window,
            args.next,
        )?)?;
        if args.by_fiat.len() > 1 {
            attach_currencies(&mut primary_val, args)?;
        }
        if args.consolidate
            && let Some(obj) = primary_val.as_object_mut()
            && let Some(nets) = obj.get("networks").and_then(serde_json::Value::as_array)
        {
            let tiers = super::consolidate::summarize_network_entries(nets);
            obj.insert("consolidated".to_owned(), serde_json::Value::Array(tiers));
        }
        super::bounded::bounded_render(&primary_val)?
    };
    if args.json_output {
        Ok(rendered)
    } else {
        let value: serde_json::Value = serde_json::from_str(&rendered)?;
        Ok(crate::presentation::plain_record(&value))
    }
}

fn attach_currencies(
    primary_val: &mut serde_json::Value,
    args: &GainsMachineArgs<'_>,
) -> CliResult<()> {
    let mut per_fiat_docs = Vec::with_capacity(args.by_fiat.len());
    for set in args.by_fiat {
        let doc: serde_json::Value = serde_json::from_str(&render::bounded_document(
            args.read,
            set,
            args.summary_only,
            args.window,
            None,
        )?)?;
        let fiat = set.first().map_or("", |item| item.fiat.as_str()).to_owned();
        per_fiat_docs.push((fiat, doc));
    }
    if let Some(primary_nets) = primary_val
        .get_mut("networks")
        .and_then(serde_json::Value::as_array_mut)
    {
        for (net_idx, net_val) in primary_nets.iter_mut().enumerate() {
            if let Some(net_obj) = net_val.as_object_mut() {
                let mut currencies = serde_json::Map::new();
                for (fiat, doc) in &per_fiat_docs {
                    if let Some(fiat_net) = doc
                        .get("networks")
                        .and_then(serde_json::Value::as_array)
                        .and_then(|arr| arr.get(net_idx))
                    {
                        currencies.insert(fiat.clone(), fiat_net.clone());
                    }
                }
                net_obj.insert(
                    "currencies".to_owned(),
                    serde_json::Value::Object(currencies),
                );
            }
        }
    }
    Ok(())
}

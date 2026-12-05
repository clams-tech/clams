#![doc = "Presents offline cached pairs, observed rate ranges and domain-computed daily means."]

use clams_rates::{CurrencyPair, FiatCode, UtcHour};
use serde_json::{Value, json};

use crate::{
    args::rates::RateRangeArgs,
    storage::{CliResult, Output, output, page_limit},
    table,
};

pub(super) fn pairs() -> CliResult<Output> {
    let engine = crate::book::open()?;
    let items = engine
        .read()?
        .rate_pairs()?
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let message = table::listing(
        &["Pair"],
        &items
            .iter()
            .map(|pair| vec![pair.clone()])
            .collect::<Vec<_>>(),
        "No rates are stored; fetch them with clams rates sync",
    );
    output(
        message,
        json!({"schema": "clams.rates-list.v1", "items": items}),
    )
}

pub(super) fn range(args: &RateRangeArgs) -> CliResult<Output> {
    let from = crate::time_input::parse_utc_hour("--from", &args.from)?;
    let to = crate::time_input::parse_utc_hour("--to", &args.to)?;
    let after =
        crate::presentation::decode_optional_cursor::<i64>(args.cursor.as_deref(), "rate range")?
            .map(UtcHour::from_unix_seconds)
            .transpose()?;
    let fiat = args.fiat.as_deref().map(FiatCode::parse).transpose()?;
    let limit = page_limit(args.limit)?.rows().try_into()?;
    let engine = crate::book::open()?;
    let read = engine.read()?;
    let pair = CurrencyPair::btc_to(match fiat {
        Some(fiat) => fiat,
        None => crate::setup::reporting_fiat(&read, None)?,
    });
    let (items, rows, next) = if args.daily {
        let page = read.daily_rate_range(&pair, from..to, after, limit)?;
        let items = page
            .items
            .iter()
            .map(|day| {
                json!({
                    "day": super::day_text(day.day),
                    "price": day.price.to_string(),
                    "samples": day.samples,
                    "sources": day.sources.iter().map(clams_rates::Source::as_str).collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>();
        let rows = page
            .items
            .iter()
            .map(|day| {
                vec![
                    super::day_text(day.day),
                    crate::display::decimal_text(&day.price.to_string()),
                    day.samples.to_string(),
                    day.sources
                        .iter()
                        .map(clams_rates::Source::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                ]
            })
            .collect::<Vec<_>>();
        (
            items,
            table::render(&["Day", "Mean price", "Samples", "Sources"], &rows),
            page.next,
        )
    } else {
        let page = read.rate_range(&pair, from..to, after, limit)?;
        let items = page.items.iter().map(super::rate_json).collect::<Vec<_>>();
        let rows = page
            .items
            .iter()
            .map(|rate| {
                vec![
                    super::hour_time(rate.at()),
                    crate::display::decimal_text(&rate.price().to_string()),
                    rate.granularity().as_str().to_owned(),
                    rate.source().as_str().to_owned(),
                ]
            })
            .collect::<Vec<_>>();
        (
            items,
            table::render(&["Hour", "Price", "Granularity", "Source"], &rows),
            page.next,
        )
    };
    range_output(&pair, args, rows, &items, next)
}

fn range_output(
    pair: &CurrencyPair,
    args: &RateRangeArgs,
    mut message: String,
    items: &[Value],
    next: Option<UtcHour>,
) -> CliResult<Output> {
    let next_cursor = next
        .map(|hour| crate::presentation::encode_cursor(&hour.unix_seconds()))
        .transpose()?;
    if let Some(cursor) = next_cursor.as_deref() {
        crate::presentation::push_continuation(&mut message, cursor);
    }
    let text = if crate::presentation::plain() {
        message
    } else {
        format!("{pair}\n{message}")
    };
    output(
        text,
        json!({"schema": "clams.rates-range.v1", "pair": pair.to_string(), "daily": args.daily, "items": items, "next": next_cursor}),
    )
}

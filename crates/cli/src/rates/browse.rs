#![doc = "Presents offline cached pairs, observed rate ranges and domain-computed daily means."]

use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_rates::{CurrencyPair, FiatCode, UtcHour};
use serde_json::{Value, json};

use crate::{
    args::rates::RateRangeArgs,
    storage::{CliResult, Output, output, page_limit},
    table,
};

pub(super) fn pairs() -> CliResult<Output> {
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let items = engine
        .read()?
        .rate_pairs()?
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let message = table::render(
        &["PAIR"],
        &items
            .iter()
            .map(|pair| vec![pair.clone()])
            .collect::<Vec<_>>(),
    );
    output(
        message,
        json!({"schema": "clams.rates-pairs.v1", "items": items}),
    )
}

pub(super) fn range(args: &RateRangeArgs) -> CliResult<Output> {
    let from = UtcHour::parse_unix_seconds(&args.from)?;
    let to = UtcHour::parse_unix_seconds(&args.to)?;
    let after = args
        .cursor
        .as_deref()
        .map(UtcHour::parse_unix_seconds)
        .transpose()?;
    let fiat = args.fiat.as_deref().map(FiatCode::parse).transpose()?;
    let limit = page_limit(args.limit)?.rows().try_into()?;
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let read = engine.read()?;
    let pair = CurrencyPair::btc_to(match fiat {
        Some(fiat) => fiat,
        None => crate::setup::reporting_fiat(&read, None)?,
    });
    let (items, rows, next) = if args.daily {
        let page = read.daily_rate_range(&pair, from..to, after, limit)?;
        let items = page.items.iter().map(|day| json!({"day": day.day.unix_seconds(), "price": day.price.to_string(), "samples": day.samples, "sources": day.sources.iter().map(|source| source.as_str()).collect::<Vec<_>>()})).collect::<Vec<_>>();
        let rows = page
            .items
            .iter()
            .map(|day| {
                vec![
                    day.day.unix_seconds().to_string(),
                    day.price.to_string(),
                    day.samples.to_string(),
                    day.sources
                        .iter()
                        .map(|source| source.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                ]
            })
            .collect::<Vec<_>>();
        (
            items,
            table::render(&["DAY", "MEAN PRICE", "SAMPLES", "SOURCES"], &rows),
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
                    rate.at().unix_seconds().to_string(),
                    rate.price().to_string(),
                    rate.granularity().as_str().to_owned(),
                    rate.source().as_str().to_owned(),
                ]
            })
            .collect::<Vec<_>>();
        (
            items,
            table::render(&["HOUR", "PRICE", "GRANULARITY", "SOURCE"], &rows),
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
    if let Some(next) = next {
        crate::presentation::push_continuation(&mut message, &next.unix_seconds().to_string());
    }
    output(
        format!("{pair}\n{message}"),
        json!({"schema": "clams.rates-range.v1", "pair": pair.to_string(), "daily": args.daily, "items": items, "next": next.map(UtcHour::unix_seconds)}),
    )
}

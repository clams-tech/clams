#![doc = r" Parsing and rendering of the rates CSV archive and recent formats."]
use std::fmt::Write;

use crate::{
    batch::{BatchKind, RateBatch},
    error::{ParseError, RowError},
    pair::CurrencyPair,
    plan::{CurrentRequest, RecentRequest},
    rate::{Granularity, Rate, Source, parse_price},
    time::UtcHour,
};

#[doc = "Most rows an archive may carry: about 114 years of hourly rates."]
pub const MAX_ARCHIVE_ROWS: usize = 1_000_000;
const HEADER: &str = "timestamp,price,granularity,source";

#[doc = "Strictly parse a bulk archive for `pair`."]
#[doc = ""]
#[doc = "The format is UTF-8 text with LF line endings: the header `timestamp,price,granularity,source`"]
#[doc = "then one row per rate, such as `1704067200,42000.5,hour,bitstamp`. The timestamp is the Unix"]
#[doc = "second of the hour at whose end the price was observed, on the hour and strictly ascending."]
#[doc = "Prices are plain positive decimals. Granularity is `hour` or `day`. The source names the"]
#[doc = "provenance (see [`Source`]). Anything else rejects the entire archive: no row is skipped or"]
#[doc = "repaired."]
#[doc = ""]
#[doc = "```"]
#[doc = "use clams_rates::parse_archive;"]
#[doc = ""]
#[doc = "let body = b\"timestamp,price,granularity,source\\n1704067200,42000.5,hour,bitstamp\\n\";"]
#[doc = "let batch = parse_archive(&\"BTC-USD\".parse()?, body, 1024)?;"]
#[doc = "assert_eq!(batch.rates().len(), 1);"]
#[doc = "# Ok::<(), Box<dyn std::error::Error>>(())"]
#[doc = "```"]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects payloads over `max_bytes` or [`MAX_ARCHIVE_ROWS`], an empty archive, and any"]
#[doc = "malformed, unordered, or invalid row."]
pub fn parse_archive(
    pair: &CurrencyPair,
    body: &[u8],
    max_bytes: usize,
) -> Result<RateBatch, ParseError> {
    let rates = parse_rows(body, max_bytes)?;
    if rates.is_empty() {
        return Err(ParseError::Empty);
    }
    Ok(RateBatch::new(pair.clone(), BatchKind::Archive, rates)?)
}

#[doc = "Strictly parse a recent-rate response for `request`."]
#[doc = ""]
#[doc = "The format matches [`parse_archive`]. Rows must lie inside the requested window, and being"]
#[doc = "strictly ascending they cannot outnumber its hours. An empty list is valid: the server had"]
#[doc = "no rates in the window yet."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects payloads over `max_bytes`, malformed or unordered rows, and rows outside the window."]
pub fn parse_recent(
    request: &RecentRequest,
    body: &[u8],
    max_bytes: usize,
) -> Result<RateBatch, ParseError> {
    let rates = parse_rows(body, max_bytes)?;
    if rates
        .iter()
        .any(|rate| rate.at() < request.start() || rate.at() > request.end())
    {
        return Err(ParseError::OutOfWindow);
    }
    Ok(RateBatch::new(
        request.pair().clone(),
        BatchKind::Recent,
        rates,
    )?)
}

#[doc = "Strictly parse a current-rate response for `request`."]
#[doc = ""]
#[doc = "Accepts zero or one rate at or before `request.at()`. An empty response is valid when the"]
#[doc = "server has no current price yet."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects payloads over `max_bytes`, multiple rows, malformed rows, or future timestamps."]
pub fn parse_current(
    request: &CurrentRequest,
    body: &[u8],
    max_bytes: usize,
) -> Result<RateBatch, ParseError> {
    let rates = parse_rows(body, max_bytes)?;
    if rates.len() > 1 || rates.iter().any(|rate| rate.at() > request.at()) {
        return Err(ParseError::OutOfWindow);
    }
    Ok(RateBatch::new(
        request.pair().clone(),
        BatchKind::Recent,
        rates,
    )?)
}

#[doc = "Render rates in the wire format read by [`parse_archive`] and [`parse_recent`]."]
#[doc = ""]
#[doc = "```"]
#[doc = "use clams_rates::{Granularity, Rate, Source, UtcHour, parse_price, render_rates};"]
#[doc = ""]
#[doc = "let rate = Rate::new("]
#[doc = "    UtcHour::from_unix_seconds(1_704_067_200)?,"]
#[doc = "    parse_price(\"42000.5\")?,"]
#[doc = "    Granularity::Hour,"]
#[doc = "    Source::BITSTAMP,"]
#[doc = ")?;"]
#[doc = "assert_eq!("]
#[doc = "    render_rates(&[rate])?,"]
#[doc = "    \"timestamp,price,granularity,source\\n1704067200,42000.5,hour,bitstamp\\n\""]
#[doc = ");"]
#[doc = "# Ok::<(), Box<dyn std::error::Error>>(())"]
#[doc = "```"]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns the formatter failure, which cannot occur when writing to a string."]
pub fn render_rates(rates: &[Rate]) -> Result<String, std::fmt::Error> {
    let mut text = String::with_capacity(rates.len().saturating_mul(40));
    writeln!(text, "{HEADER}")?;
    for rate in rates {
        writeln!(
            text,
            "{},{},{},{}",
            rate.at(),
            rate.price(),
            rate.granularity().as_str(),
            rate.source().as_str()
        )?;
    }
    Ok(text)
}

fn parse_rows(body: &[u8], max_bytes: usize) -> Result<Vec<Rate>, ParseError> {
    if body.len() > max_bytes {
        return Err(ParseError::TooLarge);
    }
    let text = std::str::from_utf8(body).map_err(ParseError::Utf8)?;
    let mut lines = text.strip_suffix('\n').unwrap_or(text).split('\n');
    if lines.next() != Some(HEADER) {
        return Err(ParseError::Header);
    }
    let mut rates = Vec::new();
    for (line_number, line) in (2..).zip(lines) {
        if rates.len() == MAX_ARCHIVE_ROWS {
            return Err(ParseError::TooManyRows);
        }
        rates.push(parse_row(line).map_err(|source| ParseError::Row {
            line: line_number,
            source,
        })?);
    }
    Ok(rates)
}

fn parse_row(line: &str) -> Result<Rate, RowError> {
    let mut fields = line.split(',');
    let (Some(timestamp), Some(price), Some(granularity), Some(source), None) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return Err(RowError::Fields);
    };
    let parsed_source = match Source::parse(source) {
        Ok(parsed) => parsed,
        Err(error) => return Err(RowError::Source(error.into())),
    };
    Ok(Rate::new(
        UtcHour::parse_unix_seconds(timestamp)?,
        parse_price(price)?,
        Granularity::parse(granularity).ok_or(RowError::Granularity)?,
        parsed_source,
    )?)
}

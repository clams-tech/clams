#![doc = r" Bitstamp BTC-USD OHLC candle fetching into the USD series."]
use std::time::Duration;

use clams_rates::{UtcHour, parse_price};
use rust_decimal::Decimal;
use serde::Deserialize;

use super::{Fetcher, UpstreamError};

#[doc = "Bitstamp's public OHLC API root."]
pub(crate) const OHLC_ROOT: &str = "https://www.bitstamp.net/api/v2/ohlc/";
#[doc = "Bitstamp's public ticker API root."]
pub(crate) const TICKER_ROOT: &str = "https://www.bitstamp.net/api/v2/ticker/";
const SLUG: &str = "btcusd";
const PAIR: &str = "BTC/USD";
#[doc = "First hour Bitstamp lists BTC-USD candles (2011-09-13 00:00 UTC)."]
const GENESIS_SECONDS: i64 = 1_315_872_000;
const PAGE_HOURS: i64 = 1000;
const MAX_PAGES: usize = 40;
const SECONDS_PER_HOUR: i64 = 3600;

#[derive(Deserialize)]
struct Response {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    pair: String,
    ohlc: Vec<Candle>,
}

#[derive(Deserialize)]
struct Candle {
    timestamp: String,
    close: String,
}

#[derive(Deserialize)]
struct TickerResponse {
    last: String,
}

#[doc = "Parse Bitstamp's latest BTC-USD ticker price."]
pub(crate) fn parse_ticker(body: &[u8]) -> Result<Decimal, UpstreamError> {
    let response: TickerResponse = serde_json::from_slice(body).map_err(UpstreamError::Json)?;
    Ok(parse_price(&response.last)?)
}

#[doc = "Fetch Bitstamp's current BTC-USD ticker price."]
pub(crate) async fn fetch_ticker(fetcher: &Fetcher, root: &str) -> Result<Decimal, UpstreamError> {
    let url = format!("{root}{SLUG}/");
    let body = fetcher.get(&url, &[]).await?;
    parse_ticker(&body)
}

#[doc = "Parse one BTC-USD OHLC response for the candles that start in `first..=last`."]
#[doc = ""]
#[doc = "Each candle's close becomes a value labelled by the hour at which the candle ends, one hour"]
#[doc = "after its start timestamp, so no value is attributed to a time before it was known."]
pub(crate) fn parse_candles(
    body: &[u8],
    first: UtcHour,
    last: UtcHour,
) -> Result<Vec<(UtcHour, Decimal)>, UpstreamError> {
    let response: Response = serde_json::from_slice(body).map_err(UpstreamError::Json)?;
    if response.data.pair != PAIR {
        return Err(UpstreamError::WrongMarket);
    }
    response
        .data
        .ohlc
        .iter()
        .map(|candle| {
            let start = UtcHour::parse_unix_seconds(&candle.timestamp)?;
            if start < first || start > last {
                return Err(UpstreamError::OutOfWindow);
            }
            Ok((start.checked_add_hours(1)?, parse_price(&candle.close)?))
        })
        .collect()
}

#[doc = "Candles fetched in one call and whether the call reached the present."]
#[derive(Debug)]
pub(crate) struct Fetched {
    pub rows: Vec<(UtcHour, Decimal)>,
    pub complete: bool,
}

#[doc = "Fetch every complete candle after the stored `after` label, up to the hour ending at `now`."]
#[doc = ""]
#[doc = "A candle that starts at hour `S` is complete once `S + 1h <= now`, so the newest label"]
#[doc = "returned is `now` itself. Windows are fixed 1000-hour pages walked forward, requested as"]
#[doc = "`start` plus a `limit` of the page's hours, because Bitstamp ignores `start` whenever `end`"]
#[doc = "is also sent. At most 40 pages"]
#[doc = "are walked per call; `complete` is false when more remain, so the caller can persist and"]
#[doc = "continue."]
pub(crate) async fn fetch_new(
    fetcher: &Fetcher,
    root: &str,
    after: Option<UtcHour>,
    now: UtcHour,
    pause: Duration,
) -> Result<Fetched, UpstreamError> {
    let last = now.hours().saturating_sub(1);
    let mut start = after.map_or(GENESIS_SECONDS / SECONDS_PER_HOUR, UtcHour::hours);
    let url = format!("{root}{SLUG}/");
    let mut rows = Vec::new();
    for _ in 0..MAX_PAGES {
        if start > last {
            break;
        }
        let end = last.min(start.saturating_add(PAGE_HOURS - 1));
        let (first, last_start) = (UtcHour::from_hours(start)?, UtcHour::from_hours(end)?);
        let (start_text, limit_text) = (
            first.unix_seconds().to_string(),
            end.saturating_sub(start).saturating_add(1).to_string(),
        );
        let query = [
            ("step", "3600"),
            ("start", start_text.as_str()),
            ("limit", limit_text.as_str()),
        ];
        let body = fetcher.get(&url, &query).await?;
        rows.extend(parse_candles(&body, first, last_start)?);
        start = end.saturating_add(1);
        tokio::time::sleep(pause).await;
    }
    Ok(Fetched {
        rows,
        complete: start > last,
    })
}

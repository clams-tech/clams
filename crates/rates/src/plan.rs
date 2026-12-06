#![doc = r" Planning of archive and recent rate requests from stored pair state."]
use crate::{error::ModelError, pair::CurrencyPair, time::UtcHour};

#[doc = "Most hourly rates one recent-rate request may ask for."]
#[doc = ""]
#[doc = "A pair whose coverage ends more than this many hours before now is refreshed from the bulk"]
#[doc = "archive instead, so a recent request is always one bounded window."]
pub const MAX_RECENT_RATES: i64 = 1000;

#[doc = "Rate coverage held locally for one pair. This is the planner's only per-pair input."]
#[doc = ""]
#[doc = "It describes stored rates, never transactions, wallets, or amounts."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairState {
    pair: CurrencyPair,
    archive_through: Option<UtcHour>,
    latest: Option<UtcHour>,
    archive_etag: Option<String>,
}

impl PairState {
    #[doc = "Coverage for `pair`: the end of the stored archive, if any, and the newest stored rate."]
    #[must_use]
    pub const fn new(
        pair: CurrencyPair,
        archive_through: Option<UtcHour>,
        latest: Option<UtcHour>,
    ) -> Self {
        Self {
            pair,
            archive_through,
            latest,
            archive_etag: None,
        }
    }

    #[doc = "A pair with nothing stored."]
    #[must_use]
    pub const fn empty(pair: CurrencyPair) -> Self {
        Self::new(pair, None, None)
    }

    #[doc = "Attach the stored archive `ETag` to send in `If-None-Match` when refreshing the archive."]
    #[must_use]
    pub fn with_archive_etag(mut self, etag: Option<String>) -> Self {
        self.archive_etag = etag;
        self
    }

    #[doc = "The pair."]
    #[must_use]
    pub const fn pair(&self) -> &CurrencyPair {
        &self.pair
    }

    #[doc = "The newest stored rate hour, if any."]
    #[must_use]
    pub const fn latest(&self) -> Option<UtcHour> {
        self.latest
    }

    #[doc = "The stored archive `ETag`, if any."]
    #[must_use]
    pub fn archive_etag(&self) -> Option<&str> {
        self.archive_etag.as_deref()
    }
}

#[doc = "Download the complete bulk archive for a pair."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveRequest {
    pair: CurrencyPair,
    if_none_match: Option<String>,
}

impl ArchiveRequest {
    #[doc = "Create an archive request for `pair`."]
    #[must_use]
    pub const fn new(pair: CurrencyPair) -> Self {
        Self {
            pair,
            if_none_match: None,
        }
    }

    #[doc = "Attach an `If-None-Match` validator."]
    #[must_use]
    pub fn with_if_none_match(mut self, etag: Option<String>) -> Self {
        self.if_none_match = etag;
        self
    }

    #[doc = "The pair to download."]
    #[must_use]
    pub const fn pair(&self) -> &CurrencyPair {
        &self.pair
    }

    #[doc = "The `If-None-Match` header value to send, if any."]
    #[must_use]
    pub fn if_none_match(&self) -> Option<&str> {
        self.if_none_match.as_deref()
    }
}

#[doc = "Fetch hourly rates from `start` through `end`, both inclusive."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentRequest {
    pair: CurrencyPair,
    start: UtcHour,
    end: UtcHour,
    if_none_match: Option<String>,
}

impl RecentRequest {
    #[doc = "Build a window of between one and [`MAX_RECENT_RATES`] hours."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects an inverted or oversized window."]
    pub fn new(pair: CurrencyPair, start: UtcHour, end: UtcHour) -> Result<Self, ModelError> {
        let candles = end.inclusive_hours_from(start);
        if !(1..=MAX_RECENT_RATES).contains(&candles) {
            return Err(ModelError::InvalidWindow);
        }
        Ok(Self {
            pair,
            start,
            end,
            if_none_match: None,
        })
    }

    #[doc = "Attach an `If-None-Match` validator."]
    #[must_use]
    pub fn with_if_none_match(mut self, etag: Option<String>) -> Self {
        self.if_none_match = etag;
        self
    }

    #[doc = "The pair to fetch."]
    #[must_use]
    pub const fn pair(&self) -> &CurrencyPair {
        &self.pair
    }

    #[doc = "First hour requested."]
    #[must_use]
    pub const fn start(&self) -> UtcHour {
        self.start
    }

    #[doc = "Last hour requested."]
    #[must_use]
    pub const fn end(&self) -> UtcHour {
        self.end
    }

    #[doc = "Number of hours the window spans."]
    #[must_use]
    pub const fn candles(&self) -> i64 {
        self.end.inclusive_hours_from(self.start)
    }

    #[doc = "The `If-None-Match` header value to send, if any."]
    #[must_use]
    pub fn if_none_match(&self) -> Option<&str> {
        self.if_none_match.as_deref()
    }
}

#[doc = "Request for the server's current rate covering `at` when closed hourly candles lag."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentRequest {
    pair: CurrencyPair,
    at: UtcHour,
}

impl CurrentRequest {
    #[doc = "Construct a request for the current rate covering `at`."]
    #[must_use]
    pub const fn new(pair: CurrencyPair, at: UtcHour) -> Self {
        Self { pair, at }
    }

    #[doc = "Pair being requested."]
    #[must_use]
    pub const fn pair(&self) -> &CurrencyPair {
        &self.pair
    }

    #[doc = "Caller's current UTC hour."]
    #[must_use]
    pub const fn at(&self) -> UtcHour {
        self.at
    }
}

#[doc = "One planned network request."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    #[doc = "Bulk historical archive."]
    Archive(ArchiveRequest),
    #[doc = "Recent rates beyond local coverage."]
    Recent(RecentRequest),
    #[doc = "Current rate covering the active UTC hour when closed candles have not caught up."]
    Current(CurrentRequest),
}

#[doc = "The requests to make now."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    requests: Vec<Request>,
}

impl Plan {
    #[doc = "Requests in execution order. Independent of one another."]
    #[must_use]
    pub fn requests(&self) -> &[Request] {
        &self.requests
    }
}

#[doc = "Decide which requests to make from local rate coverage and the current UTC hour."]
#[doc = ""]
#[doc = "Inputs are only the tracked pairs' stored coverage and `now`, the current hour floored by"]
#[doc = "the caller. No transaction, wallet, or amount can reach this function, so the requests"]
#[doc = "depend only on what rates are already held. A pair without an archive gets an archive"]
#[doc = "request. Otherwise coverage is the later of the archive end and the newest stored rate:"]
#[doc = "when it trails `now` by more than [`MAX_RECENT_RATES`] hours the archive is requested"]
#[doc = "again, and when it trails by less, one recent window from the next hour through `now` is"]
#[doc = "requested. A rate labelled `now` is the close of the hour that just ended, so it is already"]
#[doc = "complete. A fully covered pair plans nothing."]
#[doc = ""]
#[doc = "```"]
#[doc = "use clams_rates::{PairState, UtcHour, plan};"]
#[doc = ""]
#[doc = "let pair = \"BTC-USD\".parse()?;"]
#[doc = "let now = UtcHour::from_unix_seconds(1_704_067_200)?;"]
#[doc = "let first_run = plan(now, &[PairState::empty(pair)])?;"]
#[doc = "assert_eq!(first_run.requests().len(), 1);"]
#[doc = "# Ok::<(), clams_rates::ModelError>(())"]
#[doc = "```"]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails only if `now` is so early that a window start precedes the supported range."]
pub fn plan(now: UtcHour, states: &[PairState]) -> Result<Plan, ModelError> {
    let requests = states
        .iter()
        .map(|state| plan_pair(now, state))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect();
    Ok(Plan { requests })
}

fn plan_pair(now: UtcHour, state: &PairState) -> Result<Option<Request>, ModelError> {
    let pair = state.pair.clone();
    let Some(archived) = state.archive_through else {
        return Ok(Some(Request::Archive(
            ArchiveRequest::new(pair).with_if_none_match(state.archive_etag.clone()),
        )));
    };
    let covered = archived.max(state.latest.unwrap_or(archived));
    let gap = now.hours_since(covered);
    if gap <= 0 {
        return Ok(None);
    }
    if gap > MAX_RECENT_RATES {
        return Ok(Some(Request::Archive(
            ArchiveRequest::new(pair).with_if_none_match(state.archive_etag.clone()),
        )));
    }
    let window = RecentRequest::new(pair, covered.checked_add_hours(1)?, now)?;
    Ok(Some(Request::Recent(window)))
}

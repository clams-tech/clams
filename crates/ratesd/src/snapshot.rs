#![doc = r" Immutable published snapshot of archives with validators."]
use std::{collections::BTreeMap, fmt::Write};

use bytes::Bytes;
use chrono::DateTime;
use clams_rates::{
    CurrencyPair, FiatCode, ModelError, Rate, SUPPORTED_FIAT_CODES, UtcHour, render_rates,
};
use hyper::header::{HeaderValue, InvalidHeaderValue};
use sha2::{Digest, Sha256};

use crate::{
    pairs::{PairError, rates_between},
    sources::Sources,
};

const EARLIEST_HOUR: i64 = 1_230_768_000 / 3600;
const ETAG_BYTES: usize = 16;
const HTTP_DATE: &str = "%a, %d %b %Y %H:%M:%S GMT";

#[doc = "Why a snapshot could not be built."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum SnapshotError {
    #[doc = "No Bitstamp BTC-USD history is available yet."]
    #[error("no BTC-USD history is available")]
    NoHistory,
    #[doc = "A pair's rates could not be derived."]
    #[error(transparent)]
    Pair(#[from] PairError),
    #[doc = "A pair or hour was invalid."]
    #[error(transparent)]
    Model(#[from] ModelError),
    #[doc = "Rendering the archive failed."]
    #[error("rendering the archive failed")]
    Render(#[from] std::fmt::Error),
    #[doc = "A validator was not a legal header value."]
    #[error("archive validator is not a valid header value")]
    Header(#[from] InvalidHeaderValue),
    #[doc = "The archive cutoff has no calendar representation."]
    #[error("archive cutoff is not a valid date")]
    Date,
}

#[doc = "A rendered bulk archive for one pair."]
#[derive(Clone, Debug)]
pub(crate) struct Archive {
    pub body: Bytes,
    pub etag: HeaderValue,
    pub last_modified: HeaderValue,
    pub last_modified_secs: i64,
}

#[doc = "An immutable, consistent view served to clients: frozen daily archives plus the live"]
#[doc = "sources recent windows are derived from."]
#[derive(Debug)]
pub(crate) struct Snapshot {
    sources: Sources,
    archives: BTreeMap<CurrencyPair, Archive>,
    cutoff: UtcHour,
    latest: UtcHour,
    crossed: bool,
}

impl Snapshot {
    #[doc = "Render every served pair's archive through `cutoff` inclusive."]
    #[doc = ""]
    #[doc = "Pairs with no rates yet (for example crossed fiats while FRED is unavailable) get no"]
    #[doc = "archive, because clients reject empty archives."]
    pub(crate) fn build(sources: Sources, cutoff: UtcHour) -> Result<Self, SnapshotError> {
        let latest = latest_hour(&sources)?;
        let crossed = sources.has_fx();
        let earliest = UtcHour::from_hours(EARLIEST_HOUR)?;
        let last_modified_secs = cutoff.unix_seconds();
        let mut archives = BTreeMap::new();
        for pair in served_pairs()? {
            let rates = rates_between(&sources, &pair, earliest, cutoff)?;
            if !rates.is_empty() {
                archives.insert(pair, render(&rates, last_modified_secs)?);
            }
        }
        Ok(Self {
            sources,
            archives,
            cutoff,
            latest,
            crossed,
        })
    }

    #[doc = "The same archives over newer live sources, or `None` when the archives are out of date:"]
    #[doc = "the cutoff moved to `cutoff`, or FRED data appeared that they do not yet include."]
    pub(crate) fn advance(
        &self,
        sources: &Sources,
        cutoff: UtcHour,
    ) -> Option<Result<Self, SnapshotError>> {
        if self.cutoff != cutoff || self.crossed != sources.has_fx() {
            return None;
        }
        Some(latest_hour(sources).map(|latest| Self {
            sources: sources.clone(),
            archives: self.archives.clone(),
            cutoff,
            latest,
            crossed: self.crossed,
        }))
    }

    #[doc = "The newest BTC-USD hour known."]
    pub(crate) const fn latest(&self) -> UtcHour {
        self.latest
    }

    #[doc = "The archive for `pair`, if one exists."]
    pub(crate) fn archive(&self, pair: &CurrencyPair) -> Option<&Archive> {
        self.archives.get(pair)
    }

    #[doc = "Live rates for `pair` with `from <= hour <= to`, appending the current ticker rate"]
    #[doc = "when `to` includes the active hour and the closed hourly candle has not arrived yet."]
    pub(crate) fn recent(
        &self,
        pair: &CurrencyPair,
        from: UtcHour,
        to: UtcHour,
    ) -> Result<Vec<Rate>, PairError> {
        let mut rates = rates_between(&self.sources, pair, from, to)?;
        if let Some((current_hour, _)) = self.sources.current_usd()
            && current_hour >= from
            && current_hour <= to
            && rates.last().is_none_or(|last| last.at() < current_hour)
            && let Some(rate) = crate::pairs::current_rate(&self.sources, pair, current_hour)?
        {
            rates.push(rate);
        }
        Ok(rates)
    }

    #[doc = "Current rate for `pair` covering `at` (zero or one row)."]
    pub(crate) fn current(&self, pair: &CurrencyPair, at: UtcHour) -> Result<Vec<Rate>, PairError> {
        Ok(crate::pairs::current_rate(&self.sources, pair, at)?
            .into_iter()
            .collect())
    }
}

fn latest_hour(sources: &Sources) -> Result<UtcHour, SnapshotError> {
    sources.bitstamp().last_at().ok_or(SnapshotError::NoHistory)
}

fn served_pairs() -> Result<Vec<CurrencyPair>, ModelError> {
    SUPPORTED_FIAT_CODES
        .into_iter()
        .map(|quote| FiatCode::parse(quote).map(CurrencyPair::btc_to))
        .collect()
}

fn render(rates: &[Rate], last_modified_secs: i64) -> Result<Archive, SnapshotError> {
    let body = Bytes::from(render_rates(rates)?);
    let digest = Sha256::digest(&body);
    let mut hex = String::with_capacity(ETAG_BYTES * 2);
    for byte in digest.iter().take(ETAG_BYTES) {
        write!(hex, "{byte:02x}")?;
    }
    let last_modified = DateTime::from_timestamp(last_modified_secs, 0)
        .ok_or(SnapshotError::Date)?
        .format(HTTP_DATE)
        .to_string();
    Ok(Archive {
        body,
        etag: HeaderValue::from_str(&format!("\"{hex}\""))?,
        last_modified: HeaderValue::from_str(&last_modified)?,
        last_modified_secs,
    })
}

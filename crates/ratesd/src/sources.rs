#![doc = r" Collected upstream series per market."]
use std::collections::BTreeMap;

use clams_rates::UtcHour;
use rust_decimal::Decimal;

use crate::series::Series;

#[doc = "Everything rates are derived from, as loaded from disk and upstream."]
#[doc = ""]
#[doc = "The Bitstamp BTC-USD series is labelled by candle end, the `CoinCodex` series by the end of its day, and"]
#[doc = "FRED series by the end of the observation date, so every value is usable from its own hour."]
#[derive(Clone, Debug, Default)]
pub(crate) struct Sources {
    bitstamp: Series,
    coincodex: Series,
    fx: BTreeMap<&'static str, Series>,
    current_usd: Option<(UtcHour, Decimal)>,
}

impl Sources {
    #[doc = "Sources holding only the embedded prehistory."]
    pub(crate) fn with_coincodex(coincodex: Series) -> Self {
        Self {
            coincodex,
            ..Self::default()
        }
    }

    #[doc = "The Bitstamp hourly BTC-USD series."]
    pub(crate) const fn bitstamp(&self) -> &Series {
        &self.bitstamp
    }

    #[doc = "Replace the Bitstamp BTC-USD series."]
    pub(crate) fn set_bitstamp(&mut self, series: Series) {
        self.bitstamp = series;
    }

    #[doc = "The embedded `CoinCodex` daily BTC-USD closes."]
    pub(crate) const fn coincodex(&self) -> &Series {
        &self.coincodex
    }

    #[doc = "The FRED series for a quote currency."]
    pub(crate) fn fx(&self, quote: &str) -> Option<&Series> {
        self.fx.get(quote)
    }

    #[doc = "Whether any FRED series has data."]
    pub(crate) fn has_fx(&self) -> bool {
        self.fx.values().any(|series| series.last_at().is_some())
    }

    #[doc = "Replace a FRED series."]
    pub(crate) fn set_fx(&mut self, quote: &'static str, series: Series) {
        self.fx.insert(quote, series);
    }

    #[doc = "Latest live BTC-USD ticker observation for the active UTC hour, if refreshed."]
    pub(crate) const fn current_usd(&self) -> Option<(UtcHour, Decimal)> {
        self.current_usd
    }

    #[doc = "Update the live BTC-USD ticker observation."]
    pub(crate) const fn set_current_usd(&mut self, value: Option<(UtcHour, Decimal)>) {
        self.current_usd = value;
    }
}

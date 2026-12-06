#![doc = r" Refresh of the stored upstream series from Bitstamp BTC-USD and FRED."]
use std::time::Duration;

use clams_rates::UtcHour;

use crate::{
    config::Secret,
    cross::{FX_SPECS, FxSpec},
    series::{Series, SeriesError},
    sources::Sources,
    store::{Kind, Store, StoreError},
    upstream::{Fetcher, UpstreamError, bitstamp, coincodex, fred},
};

const FRED_REFRESH_HOURS: i64 = 6;
const BITSTAMP_NAME: &str = "BTC-USD";
const PAGE_PAUSE: Duration = Duration::from_millis(100);

#[doc = "Why one source could not be refreshed. The others still are."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum RefreshError {
    #[doc = "Reading or writing the data directory failed."]
    #[error(transparent)]
    Store(#[from] StoreError),
    #[doc = "An upstream request or its response failed."]
    #[error("fetching {name} failed")]
    Upstream {
        name: String,
        #[source]
        source: UpstreamError,
    },
    #[doc = "Fetched rows contradicted the stored series."]
    #[error("{name} is inconsistent with stored history")]
    Inconsistent {
        name: String,
        #[source]
        source: SeriesError,
    },
}

#[doc = "Upstream locations; tests point them at loopback servers."]
#[derive(Clone, Debug)]
pub(crate) struct Endpoints {
    pub bitstamp_root: String,
    pub bitstamp_ticker_root: Option<String>,
    pub fred_url: String,
    pub page_pause: Duration,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            bitstamp_root: bitstamp::OHLC_ROOT.to_owned(),
            bitstamp_ticker_root: Some(bitstamp::TICKER_ROOT.to_owned()),
            fred_url: fred::OBSERVATIONS_URL.to_owned(),
            page_pause: PAGE_PAUSE,
        }
    }
}

#[doc = "What one refresh pass achieved."]
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    pub errors: Vec<RefreshError>,
    pub caught_up: bool,
}

#[doc = "Owns the loaded sources and brings them up to date from Bitstamp and FRED."]
pub(crate) struct Refresher {
    fetcher: Fetcher,
    store: Store,
    endpoints: Endpoints,
    fred_key: Option<Secret>,
    sources: Sources,
    fred_checked: Option<UtcHour>,
}

impl Refresher {
    #[doc = "Load the embedded prehistory and every stored series."]
    pub(crate) async fn load(
        store: Store,
        fetcher: Fetcher,
        endpoints: Endpoints,
        fred_key: Option<Secret>,
    ) -> Result<Self, RefreshError> {
        let prehistory = coincodex::load().map_err(|source| RefreshError::Upstream {
            name: "embedded prehistory".to_owned(),
            source,
        })?;
        let mut sources = Sources::with_coincodex(prehistory);
        sources.set_bitstamp(store.load(Kind::Bitstamp, BITSTAMP_NAME).await?);
        for spec in &FX_SPECS {
            sources.set_fx(spec.quote, store.load(Kind::Fred, spec.series_id).await?);
        }
        Ok(Self {
            fetcher,
            store,
            endpoints,
            fred_key,
            sources,
            fred_checked: None,
        })
    }

    #[doc = "The sources as currently loaded."]
    pub(crate) const fn sources(&self) -> &Sources {
        &self.sources
    }

    #[doc = "Fetch everything newer than what is stored, as of the hour `now`."]
    #[doc = ""]
    #[doc = "Each source fails independently. `caught_up` is true when Bitstamp BTC-USD has no history"]
    #[doc = "left to fetch."]
    pub(crate) async fn refresh(&mut self, now: UtcHour) -> Outcome {
        let mut outcome = Outcome::default();
        match self.refresh_bitstamp(now).await {
            Ok(complete) => outcome.caught_up = complete,
            Err(error) => outcome.errors.push(error),
        }
        if let Some(ticker_root) = self.endpoints.bitstamp_ticker_root.clone() {
            match bitstamp::fetch_ticker(&self.fetcher, &ticker_root).await {
                Ok(price) => self.sources.set_current_usd(Some((now, price))),
                Err(source) => outcome.errors.push(upstream("BTC-USD ticker", source)),
            }
        }
        if self.fred_due(now) {
            let before = outcome.errors.len();
            self.refresh_fred(&mut outcome.errors).await;
            if outcome.errors.len() == before {
                self.fred_checked = Some(now);
            }
        }
        outcome
    }

    fn fred_due(&self, now: UtcHour) -> bool {
        self.fred_key.is_some()
            && self
                .fred_checked
                .is_none_or(|checked| now.hours_since(checked) >= FRED_REFRESH_HOURS)
    }

    async fn refresh_bitstamp(&mut self, now: UtcHour) -> Result<bool, RefreshError> {
        let mut series = self.sources.bitstamp().clone();
        let fetched = bitstamp::fetch_new(
            &self.fetcher,
            &self.endpoints.bitstamp_root,
            series.last_at(),
            now,
            self.endpoints.page_pause,
        )
        .await
        .map_err(|source| upstream(BITSTAMP_NAME, source))?;
        self.store_new(Kind::Bitstamp, BITSTAMP_NAME, &mut series, fetched.rows)
            .await?;
        self.sources.set_bitstamp(series);
        Ok(fetched.complete)
    }

    async fn refresh_fred(&mut self, errors: &mut Vec<RefreshError>) {
        let Some(key) = self.fred_key.clone() else {
            return;
        };
        for spec in &FX_SPECS {
            if let Err(error) = self.refresh_series(spec, &key).await {
                errors.push(error);
            }
        }
    }

    async fn refresh_series(&mut self, spec: &FxSpec, key: &Secret) -> Result<(), RefreshError> {
        let mut series = self.sources.fx(spec.quote).cloned().unwrap_or_default();
        let rows = fred::fetch_series(
            &self.fetcher,
            &self.endpoints.fred_url,
            key.expose(),
            spec,
            series.last_at(),
        )
        .await
        .map_err(|source| upstream(spec.series_id, source))?;
        self.store_new(Kind::Fred, spec.series_id, &mut series, rows)
            .await?;
        self.sources.set_fx(spec.quote, series);
        Ok(())
    }

    async fn store_new(
        &self,
        kind: Kind,
        name: &str,
        series: &mut Series,
        rows: Vec<(UtcHour, rust_decimal::Decimal)>,
    ) -> Result<(), RefreshError> {
        let added = series
            .append_newer(rows)
            .map_err(|source| RefreshError::Inconsistent {
                name: name.to_owned(),
                source,
            })?;
        if added > 0 {
            self.store.save(kind, name, series).await?;
        }
        Ok(())
    }
}

fn upstream(name: &str, source: UpstreamError) -> RefreshError {
    RefreshError::Upstream {
        name: name.to_owned(),
        source,
    }
}

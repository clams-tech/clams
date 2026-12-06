#![doc = "Rate sync request and its bounded execution against the local rate store."]

use super::{RateCoverage, RatesError, lookup::coverage_of, store::SqliteRateStore};
use crate::progress::{OperationProgress, ProgressObserver, ProgressStage, notify};
use crate::{CancellationToken, Engine};
use clams_ledger::AssetId;
use clams_rates::{
    Client, CurrencyPair, Endpoints, Limits, Outcome, Request, SyncError, SyncReport, UtcHour,
};
use clams_source::proxy::TorProxy;
use clams_storage_sqlite::api::{
    StorageError,
    catalogue::{AssetDefinition, AssetReference, CatalogueChangeSet, CatalogueMutation},
};

#[doc = r" Explicit inputs for one rate sync. Nothing here derives from transactions."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct RateSyncRequest {
    #[doc = r" The rate server. Use `Endpoints::clams()` for the public server `https://exchange-rates.clams.tech`."]
    pub endpoints: Endpoints,
    #[doc = r" Per-request timeout and body bounds."]
    pub limits: Limits,
    #[doc = r" Tracked reporting pairs, a user setting. At least one, all distinct."]
    pub pairs: Vec<CurrencyPair>,
    #[doc = r" The caller's clock in Unix seconds. The engine floors it to the UTC hour."]
    pub now_unix_seconds: i64,
    #[doc = r" Optional explicit `SOCKS5h` Tor proxy overriding the book's saved proxy setting."]
    pub tor_proxy: Option<TorProxy>,
}

impl RateSyncRequest {
    #[doc = r" Creates a rate sync request for `endpoints`, `limits`, `pairs`, and clock `now_unix_seconds`."]
    #[must_use]
    pub const fn new(
        endpoints: Endpoints,
        limits: Limits,
        pairs: Vec<CurrencyPair>,
        now_unix_seconds: i64,
    ) -> Self {
        Self {
            endpoints,
            limits,
            pairs,
            now_unix_seconds,
            tor_proxy: None,
        }
    }

    #[doc = r" Overrides the book's Tor proxy for this rate sync."]
    #[must_use]
    pub fn with_tor_proxy(mut self, tor_proxy: Option<TorProxy>) -> Self {
        self.tor_proxy = tor_proxy;
        self
    }

    #[doc = "Validates the requested pairs and clock, returning the planned UTC hour without I/O."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects empty or duplicate pair sets and out-of-range timestamps."]
    pub fn validate(&self) -> Result<UtcHour, RatesError> {
        let mut distinct = self.pairs.clone();
        distinct.sort();
        distinct.dedup();
        if self.pairs.is_empty() || distinct.len() != self.pairs.len() {
            return Err(RatesError::InvalidPairs);
        }
        Ok(UtcHour::floor_unix_seconds(self.now_unix_seconds)?)
    }
}

#[doc = r" What a sync did and the coverage it left behind."]
#[non_exhaustive]
#[derive(Debug)]
pub struct RateSyncReceipt {
    #[doc = r" The hour the sync planned against."]
    pub now: UtcHour,
    #[doc = r" Every attempted request with its outcome. Network failures appear here, not as errors."]
    pub report: SyncReport,
    #[doc = r" Coverage of each requested pair after the sync, in request order."]
    pub coverage: Vec<RateCoverage>,
}

impl Engine {
    #[doc = r" Brings stored rates for the tracked pairs up to `now`: plan from local coverage, fetch,"]
    #[doc = r" persist each batch atomically, and replan, at most eight rounds."]
    #[doc = r""]
    #[doc = r" Requests depend only on stored rate coverage and the clock. Network failures stop the"]
    #[doc = r" sync early and are reported in the receipt; rates already stored are untouched, so"]
    #[doc = r" reports keep working offline. Run on a blocking thread. `cancel` is checked before each"]
    #[doc = r" request and between body chunks."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects an invalid pair set, an out-of-range clock, cancellation, or storage failures."]
    pub fn sync_rates(
        &mut self,
        request: &RateSyncRequest,
        cancel: &CancellationToken,
        mut progress: Option<&mut dyn ProgressObserver>,
    ) -> Result<RateSyncReceipt, RatesError> {
        if cancel.is_cancelled() {
            return Err(RatesError::Cancelled);
        }
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Preparing),
        );
        let now = request.validate()?;
        let proxy = match &request.tor_proxy {
            Some(proxy) => Some(proxy.clone()),
            None => self.read()?.settings()?.tor_proxy,
        };
        let proxy_url = proxy.as_ref().map(ToString::to_string);
        let client = Client::new(request.endpoints.clone(), request.limits)
            .with_proxy(proxy_url.as_deref())?;
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::SyncingRates).with_counts(
                0,
                Some(u64::try_from(request.pairs.len()).unwrap_or(u64::MAX)),
            ),
        );
        let report = clams_rates::sync(
            &mut SqliteRateStore(&mut self.store),
            &request.pairs,
            now,
            &client,
            cancel,
        )
        .map_err(|error| match error {
            SyncError::Model(model) => RatesError::Model(model),
            SyncError::Store(store) => store,
            other => RatesError::Storage(clams_storage_sqlite::api::StorageError::Backend {
                operation: "syncing rates",
                source: Box::new(other),
            }),
        })?;
        log_outcomes(&report);
        let coverage = request
            .pairs
            .iter()
            .map(|pair| coverage_of(&self.store.rate_coverage(&pair.to_string())?, pair))
            .collect::<Result<Vec<_>, _>>()?;
        register_synced_fiats(self, &coverage)?;
        notify(
            &mut progress,
            OperationProgress::new(ProgressStage::Completed).with_counts(
                u64::try_from(coverage.len()).unwrap_or(u64::MAX),
                Some(u64::try_from(request.pairs.len()).unwrap_or(u64::MAX)),
            ),
        );
        Ok(RateSyncReceipt {
            now,
            report,
            coverage,
        })
    }
}

#[doc = r" Logs each rate request: stored counts at debug, failures with their error at warn."]
fn log_outcomes(report: &SyncReport) {
    for (request, outcome) in report.outcomes() {
        let (kind, pair) = match request {
            Request::Archive(archive) => ("archive", archive.pair().to_string()),
            Request::Recent(recent) => ("recent", recent.pair().to_string()),
            Request::Current(current) => ("current", current.pair().to_string()),
            _ => ("unknown", String::new()),
        };
        match outcome {
            Outcome::Stored(rate_count) => {
                tracing::debug!(kind, pair, rate_count, "rate request stored");
            }
            Outcome::NotModified => {
                tracing::debug!(kind, pair, "rate request not modified");
            }
            Outcome::Failed(error) => {
                tracing::warn!(
                    kind,
                    pair,
                    error = crate::logging::as_error(error),
                    "rate request failed"
                );
            }
            _ => {}
        }
    }
}

#[doc = "Registers a reporting fiat asset for each synced quote currency that is absent from the catalogue."]
fn register_synced_fiats(engine: &mut Engine, coverage: &[RateCoverage]) -> Result<(), RatesError> {
    let read = engine.read()?;
    let mut changes = Vec::new();
    for item in coverage {
        if item.latest.is_none() {
            continue;
        }
        let code = item.pair.quote().as_str();
        let reference = AssetReference::Fiat {
            code: code.to_owned(),
        };
        if read.asset_by_code(code)?.is_some() || read.asset_by_reference(&reference)?.is_some() {
            continue;
        }
        let id = AssetId::try_from_bytes(uuid::Uuid::new_v4().into_bytes())
            .map_err(|error| StorageError::InvalidInput(error.to_string()))?;
        let definition = AssetDefinition::reporting_fiat(id, code)?;
        changes.push(CatalogueMutation::PutAsset { definition });
    }
    drop(read);
    if !changes.is_empty() {
        engine.apply_catalogue(&CatalogueChangeSet { changes })?;
    }
    Ok(())
}

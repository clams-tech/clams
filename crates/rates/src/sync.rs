#![doc = r" Rate sync loop that executes planned requests against a store."]
use crate::{
    batch::RateStore,
    error::ModelError,
    http::{Cancel, Client, FetchError},
    pair::CurrencyPair,
    plan::{PairState, Request, plan},
    time::UtcHour,
};

const MAX_ROUNDS: usize = 8;

#[doc = "What happened to one planned request."]
#[derive(Debug)]
pub enum Outcome {
    #[doc = "The response was parsed and persisted; the value is the number of rates stored."]
    Stored(usize),
    #[doc = "The fetch failed. Nothing was stored, and later work does not depend on it."]
    Failed(FetchError),
}

#[doc = "Every request attempted by a sync, in order."]
#[derive(Debug, Default)]
pub struct SyncReport {
    outcomes: Vec<(Request, Outcome)>,
}

impl SyncReport {
    #[doc = "Attempted requests with their outcomes."]
    #[must_use]
    pub fn outcomes(&self) -> &[(Request, Outcome)] {
        &self.outcomes
    }

    #[doc = "Whether any request failed. Offline or rate-limited syncs report here, not as errors."]
    #[must_use]
    pub fn has_failures(&self) -> bool {
        self.outcomes
            .iter()
            .any(|(_request, outcome)| matches!(outcome, Outcome::Failed(_)))
    }
}

#[doc = "Failures that abort a sync: local storage or an unrepresentable clock."]
#[derive(Debug, thiserror::Error)]
pub enum SyncError<E> {
    #[doc = "The planner rejected `now`."]
    #[error(transparent)]
    Model(#[from] ModelError),
    #[doc = "The store failed. Network failures are never reported this way."]
    #[error("rate store failed")]
    Store(E),
}

#[doc = "Bring local rates up to date: plan, fetch, persist, and replan until covered."]
#[doc = ""]
#[doc = "`pairs` are the tracked quote currencies and `now` is the caller's current hour. Network"]
#[doc = "failures end the sync early and are returned in the report so work that does not need"]
#[doc = "fresh rates is never blocked. At most eight plan rounds run per call, and a pair's archive is"]
#[doc = "downloaded at most once per call, so a stale server archive cannot cause a download loop."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns store failures and an out-of-range `now`."]
pub fn sync<S: RateStore>(
    store: &mut S,
    pairs: &[CurrencyPair],
    now: UtcHour,
    client: &Client,
    cancel: &Cancel,
) -> Result<SyncReport, SyncError<S::Error>> {
    let mut report = SyncReport::default();
    let mut archived: Vec<CurrencyPair> = Vec::new();
    for _ in 0..MAX_ROUNDS {
        let states = pairs
            .iter()
            .map(|pair| store.state(pair))
            .collect::<Result<Vec<PairState>, _>>()
            .map_err(SyncError::Store)?;
        let planned = plan(now, &states)?;
        let requests: Vec<&Request> = planned
            .requests()
            .iter()
            .filter(|request| !is_repeat_archive(request, &archived))
            .collect();
        if requests.is_empty() {
            break;
        }
        let mut stored = 0_usize;
        let mut failed = false;
        for request in requests {
            let outcome = execute(store, client, request, cancel)?;
            match &outcome {
                Outcome::Stored(count) => stored = stored.saturating_add(*count),
                Outcome::Failed(_) => failed = true,
            }
            if let Request::Archive(archive) = request {
                archived.push(archive.pair().clone());
            }
            report.outcomes.push((request.clone(), outcome));
        }
        if failed || stored == 0 || cancel.is_cancelled() {
            break;
        }
    }
    Ok(report)
}

fn is_repeat_archive(request: &Request, archived: &[CurrencyPair]) -> bool {
    matches!(request, Request::Archive(archive) if archived.contains(archive.pair()))
}

fn execute<S: RateStore>(
    store: &mut S,
    client: &Client,
    request: &Request,
    cancel: &Cancel,
) -> Result<Outcome, SyncError<S::Error>> {
    match client.fetch(request, cancel) {
        Ok(batch) => {
            store.persist(&batch).map_err(SyncError::Store)?;
            Ok(Outcome::Stored(batch.rates().len()))
        }
        Err(error) => Ok(Outcome::Failed(error)),
    }
}

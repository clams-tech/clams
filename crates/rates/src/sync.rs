#![doc = r" Rate sync loop that executes planned requests against a store."]
use clams_ledger::CancellationToken;

use crate::{
    batch::RateStore,
    error::ModelError,
    http::{Client, FetchError, FetchResult},
    pair::CurrencyPair,
    plan::{ArchiveRequest, CurrentRequest, PairState, Request, plan},
    time::UtcHour,
};

const MAX_ROUNDS: usize = 8;

#[doc = "What happened to one planned request."]
#[non_exhaustive]
#[derive(Debug)]
pub enum Outcome {
    #[doc = "The response was parsed and persisted; the value is the number of rates stored."]
    Stored(usize),
    #[doc = "The server returned `304 Not Modified`; stored rates remain current."]
    NotModified,
    #[doc = "The fetch failed. Nothing was stored, and later work does not depend on it."]
    Failed(FetchError),
}

#[doc = "Every request attempted by a sync, in order."]
#[non_exhaustive]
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
#[non_exhaustive]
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
#[doc = "downloaded at most once per call, so a stale server archive cannot cause a download loop. When"]
#[doc = "a recent-window fetch fails with HTTP `400` due to clock skew or an expired window, the sync"]
#[doc = "falls back to downloading the pair's bulk archive once."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns store failures and an out-of-range `now`."]
pub fn sync<S: RateStore>(
    store: &mut S,
    pairs: &[CurrencyPair],
    now: UtcHour,
    client: &Client,
    cancel: &CancellationToken,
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
        let round = run_round(
            store,
            &states,
            &requests,
            client,
            cancel,
            &mut archived,
            &mut report,
        )?;
        if round.failed || round.stored == 0 || cancel.is_cancelled() {
            break;
        }
    }
    if !report.has_failures() && !cancel.is_cancelled() {
        let recent_pairs = pairs_with_recent_stored(&report);
        if !recent_pairs.is_empty() {
            fetch_current_missing(store, &recent_pairs, now, client, cancel, &mut report)?;
        }
    }
    Ok(report)
}

fn pairs_with_recent_stored(report: &SyncReport) -> Vec<CurrencyPair> {
    let mut pairs = Vec::new();
    for (request, outcome) in report.outcomes() {
        if let Request::Recent(recent) = request
            && matches!(outcome, Outcome::Stored(_))
            && !pairs.contains(recent.pair())
        {
            pairs.push(recent.pair().clone());
        }
    }
    pairs
}

fn fetch_current_missing<S: RateStore>(
    store: &mut S,
    pairs: &[CurrencyPair],
    now: UtcHour,
    client: &Client,
    cancel: &CancellationToken,
    report: &mut SyncReport,
) -> Result<(), SyncError<S::Error>> {
    for pair in pairs {
        if cancel.is_cancelled() {
            break;
        }
        let state = store.state(pair).map_err(SyncError::Store)?;
        if state.latest().is_some_and(|latest| latest >= now) {
            continue;
        }
        let request = Request::Current(CurrentRequest::new(pair.clone(), now));
        match client.fetch(&request, cancel) {
            Ok(FetchResult::Batch(batch)) => {
                let count = batch.rates().len();
                if count > 0 {
                    store.persist(&batch).map_err(SyncError::Store)?;
                }
                report.outcomes.push((request, Outcome::Stored(count)));
            }
            Ok(FetchResult::NotModified { .. }) => {
                report.outcomes.push((request, Outcome::NotModified));
            }
            Err(FetchError::Status(404)) => {}
            Err(error) => {
                report.outcomes.push((request, Outcome::Failed(error)));
            }
        }
    }
    Ok(())
}

struct RoundSummary {
    stored: usize,
    failed: bool,
}

fn run_round<S: RateStore>(
    store: &mut S,
    states: &[PairState],
    requests: &[&Request],
    client: &Client,
    cancel: &CancellationToken,
    archived: &mut Vec<CurrencyPair>,
    report: &mut SyncReport,
) -> Result<RoundSummary, SyncError<S::Error>> {
    let mut stored = 0_usize;
    let mut failed = false;
    for request in requests {
        let (executed_request, outcome) =
            execute_with_fallback(store, states, client, request, cancel, archived)?;
        match &outcome {
            Outcome::Stored(count) => stored = stored.saturating_add(*count),
            Outcome::NotModified => {}
            Outcome::Failed(_) => failed = true,
        }
        if let Request::Archive(archive) = &executed_request {
            archived.push(archive.pair().clone());
        }
        report.outcomes.push((executed_request, outcome));
    }
    Ok(RoundSummary { stored, failed })
}

fn execute_with_fallback<S: RateStore>(
    store: &mut S,
    states: &[PairState],
    client: &Client,
    request: &Request,
    cancel: &CancellationToken,
    archived: &[CurrencyPair],
) -> Result<(Request, Outcome), SyncError<S::Error>> {
    match client.fetch(request, cancel) {
        Ok(FetchResult::Batch(batch)) => {
            store.persist(&batch).map_err(SyncError::Store)?;
            Ok((request.clone(), Outcome::Stored(batch.rates().len())))
        }
        Ok(FetchResult::NotModified { .. }) => Ok((request.clone(), Outcome::NotModified)),
        Err(FetchError::Status(400)) => {
            if let Request::Recent(recent) = request
                && !archived.contains(recent.pair())
            {
                let etag = states
                    .iter()
                    .find(|state| state.pair() == recent.pair())
                    .and_then(PairState::archive_etag)
                    .map(str::to_owned);
                let fallback = Request::Archive(
                    ArchiveRequest::new(recent.pair().clone()).with_if_none_match(etag),
                );
                return execute_plain(store, client, &fallback, cancel);
            }
            Ok((request.clone(), Outcome::Failed(FetchError::Status(400))))
        }
        Err(error) => Ok((request.clone(), Outcome::Failed(error))),
    }
}

fn execute_plain<S: RateStore>(
    store: &mut S,
    client: &Client,
    request: &Request,
    cancel: &CancellationToken,
) -> Result<(Request, Outcome), SyncError<S::Error>> {
    match client.fetch(request, cancel) {
        Ok(FetchResult::Batch(batch)) => {
            store.persist(&batch).map_err(SyncError::Store)?;
            Ok((request.clone(), Outcome::Stored(batch.rates().len())))
        }
        Ok(FetchResult::NotModified { .. }) => Ok((request.clone(), Outcome::NotModified)),
        Err(error) => Ok((request.clone(), Outcome::Failed(error))),
    }
}

fn is_repeat_archive(request: &Request, archived: &[CurrencyPair]) -> bool {
    matches!(request, Request::Archive(archive) if archived.contains(archive.pair()))
}

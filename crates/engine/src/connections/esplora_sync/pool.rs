#![doc = "Runs batches of Esplora requests concurrently inside a diagnostics span."]

use std::{
    panic::resume_unwind,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
};

use super::error::EsploraSyncError;

#[cfg(debug_assertions)]
#[doc = "Runs one batch of provider requests inside a diagnostics span on the calling thread."]
pub(super) fn traced<T>(
    items: usize,
    run: impl FnOnce() -> Result<T, EsploraSyncError>,
) -> Result<T, EsploraSyncError> {
    let span = tracing::info_span!(
        target: "clams::diagnostics",
        "clams_operation",
        operation = "provider_fetch",
        stage = "acquire",
        provider = "esplora",
        outcome_class = tracing::field::Empty,
        work_items = u64::try_from(items).unwrap_or(u64::MAX),
    );
    let outcome = span.in_scope(run);
    span.record(
        "outcome_class",
        if outcome.is_ok() {
            "succeeded"
        } else {
            "failed"
        },
    );
    outcome
}

#[cfg(not(debug_assertions))]
#[doc = "Runs one batch of provider requests."]
pub(super) fn traced<T>(
    _items: usize,
    run: impl FnOnce() -> Result<T, EsploraSyncError>,
) -> Result<T, EsploraSyncError> {
    run()
}

#[doc = "Runs `work` on every item with at most `width` calls in flight and returns the results in item order."]
#[doc = ""]
#[doc = "The first failure stops the remaining items from starting and is returned."]
pub(super) fn parallel_map<I: Sync, O: Send>(
    items: &[I],
    width: usize,
    work: impl Fn(&I) -> Result<O, EsploraSyncError> + Sync,
) -> Result<Vec<O>, EsploraSyncError> {
    traced(items.len(), || spread(items, width, work))
}

fn spread<I: Sync, O: Send>(
    items: &[I],
    width: usize,
    work: impl Fn(&I) -> Result<O, EsploraSyncError> + Sync,
) -> Result<Vec<O>, EsploraSyncError> {
    let workers = width.min(items.len());
    if workers <= 1 {
        return items.iter().map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let done = thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| scope.spawn(|| drain(items, &next, &failed, &work)))
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap_or_else(|panic| resume_unwind(panic)))
            .collect::<Result<Vec<_>, EsploraSyncError>>()
    })?;
    let mut indexed: Vec<(usize, O)> = done.into_iter().flatten().collect();
    indexed.sort_by_key(|(index, _)| *index);
    Ok(indexed.into_iter().map(|(_, output)| output).collect())
}

fn drain<I, O>(
    items: &[I],
    next: &AtomicUsize,
    failed: &AtomicBool,
    work: &impl Fn(&I) -> Result<O, EsploraSyncError>,
) -> Result<Vec<(usize, O)>, EsploraSyncError> {
    let mut done = Vec::new();
    while !failed.load(Ordering::Acquire) {
        let index = next.fetch_add(1, Ordering::AcqRel);
        let Some(item) = items.get(index) else {
            break;
        };
        match work(item) {
            Ok(output) => done.push((index, output)),
            Err(error) => {
                failed.store(true, Ordering::Release);
                return Err(error);
            }
        }
    }
    Ok(done)
}

#![doc = "Async runtime driver for NWC calls with cancellation polling."]

use super::NwcConnectionError;
use crate::CancellationToken;
use std::{future::Future, time::Duration};
use tokio::time::error::Elapsed;
use tokio_util::sync::CancellationToken as TokioCancellationToken;

struct PollTick;

impl From<Elapsed> for PollTick {
    fn from(_: Elapsed) -> Self {
        Self
    }
}

const CANCEL_POLL: Duration = Duration::from_millis(10);

pub(super) fn ensure_sync_context() -> Result<(), NwcConnectionError> {
    if tokio::runtime::Handle::try_current().is_ok() {
        return Err(NwcConnectionError::NestedRuntime);
    }
    Ok(())
}

pub(super) fn drive<F: Future>(
    runtime: &tokio::runtime::Runtime,
    future: F,
    cancellation: &CancellationToken,
    relay_cancellation: &TokioCancellationToken,
) -> Result<F::Output, NwcConnectionError> {
    ensure_sync_context()?;
    if cancellation.is_cancelled() {
        relay_cancellation.cancel();
    }
    Ok(runtime.block_on(async {
        let mut future = Box::pin(future);
        loop {
            match tokio::time::timeout(CANCEL_POLL, &mut future)
                .await
                .map_err(PollTick::from)
            {
                Ok(result) => return result,
                Err(PollTick) => {
                    if cancellation.is_cancelled() {
                        relay_cancellation.cancel();
                    }
                }
            }
        }
    }))
}


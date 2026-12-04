#![doc = "Cooperative cancellation token observed before and during long-running operations."]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[doc = "Cooperative cancellation observed before irreversible work starts."]
#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    #[doc = "Constructs an uncancelled token."]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[doc = "Requests cancellation for every clone of this token."]
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    #[doc = "Returns whether cancellation has been requested."]
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}


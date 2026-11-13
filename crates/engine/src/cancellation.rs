#![doc = "Cooperative cancellation token observed before irreversible work starts."]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[doc = r" Cooperative cancellation observed before irreversible work starts."]
#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    #[doc = r" Requests cancellation for every clone of this token."]
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    #[doc = r" Returns whether cancellation has been requested."]
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

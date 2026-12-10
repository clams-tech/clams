#![doc = r" Caller-supplied cancellation and deadline control for one plugin call."]

use std::fmt;
use std::time::Instant;

use clams_ledger::CancellationToken;

#[doc = r" Caller-supplied cancellation and deadline control for one plugin call."]
#[non_exhaustive]
#[derive(Clone, Default)]
pub struct CallControl {
    #[doc = r" Optional absolute deadline; the call stops at the earlier of this and its wall-time bound."]
    pub deadline: Option<Instant>,
    cancellation: CancellationToken,
}

impl CallControl {
    #[doc = r" Creates call control with an optional deadline and cancellation token."]
    #[must_use]
    pub const fn new(deadline: Option<Instant>, cancellation: CancellationToken) -> Self {
        Self {
            deadline,
            cancellation,
        }
    }

    #[doc = r" Creates call control with an absolute deadline."]
    #[must_use]
    pub fn with_deadline(deadline: Instant) -> Self {
        Self {
            deadline: Some(deadline),
            cancellation: CancellationToken::new(),
        }
    }

    #[doc = r" Creates call control observing `cancellation`."]
    #[must_use]
    pub const fn with_cancellation(cancellation: CancellationToken) -> Self {
        Self {
            deadline: None,
            cancellation,
        }
    }

    #[doc = r" The optional caller deadline."]
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    #[doc = r" The cooperative cancellation token."]
    #[must_use]
    pub const fn cancellation(&self) -> &CancellationToken {
        &self.cancellation
    }

    #[doc = r" Reports whether cancellation has been requested."]
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }
}

impl From<CancellationToken> for CallControl {
    fn from(cancellation: CancellationToken) -> Self {
        Self::with_cancellation(cancellation)
    }
}

impl From<&CancellationToken> for CallControl {
    fn from(cancellation: &CancellationToken) -> Self {
        Self::with_cancellation(cancellation.clone())
    }
}

impl fmt::Debug for CallControl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CallControl")
            .field("deadline", &self.deadline)
            .field("is_cancelled", &self.cancellation.is_cancelled())
            .finish()
    }
}

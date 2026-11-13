#![doc = "Durable counters: monotonic revisions and never-reused generations shared by every stored fact."]

use serde::{Deserialize, Serialize};

#[doc = r" Largest portable revision, generation, ordinal, or persisted count."]
#[doc = r""]
#[doc = r" The shared range intentionally fits `SQLite`'s signed exact integer domain."]
pub const MAX_DURABLE_COUNTER: u64 = i64::MAX.unsigned_abs();

#[doc = r" Monotonic revision within a root."]
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Revision(pub u64);

impl Revision {
    #[doc = r" Returns the next revision, or `None` when it would leave the portable counter range."]
    #[must_use]
    pub fn checked_next(self) -> Option<Self> {
        self.0
            .checked_add(1)
            .filter(|next| *next <= MAX_DURABLE_COUNTER)
            .map(Self)
    }
}

#[doc = r" Never-reused generation fencing stale work for a logical object."]
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Generation(pub u64);

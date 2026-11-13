#![doc = r" Typed bounded issue review reads: pinned cursors."]

use clams_ledger::Uuid;
use serde::{Deserialize, Serialize};

use clams_ledger::Revision;

mod records;

pub use records::{MAX_REVIEW_ID_BYTES, ReviewCursor};

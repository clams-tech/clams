#![doc = r" Typed bounded issue review reads: pinned cursors."]

use crate::api::RootId;
use clams_ledger::Revision;
use serde::{Deserialize, Serialize};

mod records;

pub use records::{MAX_REVIEW_ID_BYTES, ReviewCursor};

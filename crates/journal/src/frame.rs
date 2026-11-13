#![doc = r" Exact encoded size of a journal frame, the per-journal bound on stored journals."]

use crate::{JournalEnvelope, JournalOrigin};
use clams_ledger::{JournalId, Posting};

use crate::artifact::ArtifactError;

mod bounds;

pub use bounds::{JournalFrameLimits, encoded_journal_frame_len, encoded_journal_frame_parts_len};

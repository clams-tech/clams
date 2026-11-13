#![doc = r" Capture manifest format, artifact file names and size bounds."]
use serde::{Deserialize, Serialize};

use crate::{CaptureKind, CaptureState, Reason, RunId};

pub(crate) const MANIFEST_NAME: &str = "manifest.json";
pub(crate) const SUMMARY_NAME: &str = "summary.json";
pub(crate) const EVENTS_NAME: &str = "events.jsonl";
pub(crate) const SUMMARY_TEMP: &str = ".summary.tmp";
pub(crate) const MANIFEST_TEMP: &str = ".manifest.tmp";
pub(crate) const REFUSALS_DIR: &str = "refusals";
pub(crate) const MAX_MANIFEST_BYTES: u64 = 1_024;
pub(crate) const MAX_SUMMARY_BYTES: u64 = 65_536;
pub(crate) const MAX_REASON_ROWS: usize = 16;
pub(crate) const MAX_RUN_BYTES: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_RETENTION_BYTES: u64 = 511 * 1024 * 1024;
pub(crate) const MAX_STATUS_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Manifest {
    pub(crate) schema_version: u8,
    pub(crate) run_id: RunId,
    pub(crate) capture_kind: CaptureKind,
    pub(crate) state: CaptureState,
    pub(crate) reasons: Vec<Reason>,
    pub(crate) dropped_records: u64,
    pub(crate) reserved_bytes: u64,
    pub(crate) artifact_bytes: u64,
}

impl Manifest {
    pub(crate) fn collecting(run_id: RunId, capture_kind: CaptureKind) -> Self {
        Self {
            schema_version: 1,
            run_id,
            capture_kind,
            state: CaptureState::Collecting,
            reasons: Vec::new(),
            dropped_records: 0,
            reserved_bytes: MAX_RUN_BYTES,
            artifact_bytes: 0,
        }
    }

    pub(crate) fn valid(&self) -> bool {
        if self.schema_version != 1
            || self.reasons.len() > MAX_REASON_ROWS
            || self.reserved_bytes > MAX_RUN_BYTES
            || self.artifact_bytes > MAX_RUN_BYTES
        {
            return false;
        }
        match self.state {
            CaptureState::Collecting => self.reserved_bytes == MAX_RUN_BYTES,
            CaptureState::Complete => {
                self.reserved_bytes == 0 && self.reasons.is_empty() && self.dropped_records == 0
            }
            CaptureState::Incomplete => true,
            CaptureState::Refused => {
                self.reserved_bytes == 0 && self.artifact_bytes == 0 && !self.reasons.is_empty()
            }
            CaptureState::Unavailable => false,
        }
    }

    pub(crate) fn safe_reasons(&self) -> Vec<Reason> {
        self.reasons.iter().copied().take(MAX_REASON_ROWS).collect()
    }
}

#![doc = r" Grouped journal count results with their result-size accounting."]

use crate::api::StorageError;
use crate::api::journal::{
    JournalConnectionCount, JournalConnectionKindCount, JournalCountSummary, JournalKindCount,
    JournalReadLimits,
};

#[doc = "Grouped count results with their bounded result-size accounting."]
pub(super) struct GroupedCounts {
    limits: JournalReadLimits,
    result_rows: u64,
    pub(super) by_kind: Vec<JournalKindCount>,
    pub(super) by_connection: Vec<JournalConnectionCount>,
    pub(super) by_connection_kind: Vec<JournalConnectionKindCount>,
}

impl GroupedCounts {
    pub(super) const fn new(limits: JournalReadLimits) -> Self {
        Self {
            limits,
            result_rows: 0,
            by_kind: Vec::new(),
            by_connection: Vec::new(),
            by_connection_kind: Vec::new(),
        }
    }

    #[doc = "Counts one result group against the row limit."]
    pub(super) fn charge(&mut self) -> Result<(), StorageError> {
        self.result_rows = self.result_rows.checked_add(1).ok_or_else(|| {
            StorageError::InvalidInput("journal count groups overflowed".to_owned())
        })?;
        if self.result_rows > self.limits.max_rows {
            return Err(StorageError::LimitExceeded {
                resource: "journal count groups",
                maximum: self.limits.max_rows,
                actual: self.result_rows,
            });
        }
        Ok(())
    }

    pub(super) fn into_summary(self, total: u64) -> JournalCountSummary {
        JournalCountSummary {
            total,
            by_kind: self.by_kind,
            by_connection: self.by_connection,
            by_connection_kind: self.by_connection_kind,
        }
    }
}

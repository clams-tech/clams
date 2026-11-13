#![doc = r" Journal report queries, cursors and pages."]

use super::{
    AccountId, ArtifactError, AssetId, ConnectionId, DateTime, Deserialize, Generation,
    JournalEvent, JournalId, MAX_JOURNAL_ASSET_FILTERS, Revision, Serialize, Utc, Uuid,
    is_lower_hex, uuid_serde,
};

#[doc = r" Stable report-order cursor using `(timestamp, journal_id)` without event kind."]
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct JournalReportCursor {
    #[doc = r" Root identity which issued the cursor."]
    #[serde(with = "uuid_serde")]
    pub root_id: Uuid,
    #[doc = r" Root incarnation which issued the cursor."]
    pub instance_epoch: Generation,
    #[doc = r" Journal generation which issued the cursor."]
    pub generation: Generation,
    #[doc = r" Live event metadata view revision."]
    pub metadata_revision: Revision,
    #[doc = r" Digest of the report selection."]
    pub query_digest: String,
    #[doc = r" Last returned journal timestamp seconds."]
    pub timestamp_seconds: i64,
    #[doc = r" Last returned journal timestamp nanoseconds."]
    pub timestamp_nanos: u32,
    #[doc = r" Last returned journal identity."]
    pub journal_id: String,
}

#[doc = r" Narrow filters for deterministic chronological report traversal."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JournalReportQuery {
    #[doc = r" Inclusive lower timestamp bound."]
    pub time_from: Option<DateTime<Utc>>,
    #[doc = r" Exclusive upper timestamp bound."]
    pub time_to: Option<DateTime<Utc>>,
    #[doc = r" Optional effective posting-account selection."]
    pub account_id: Option<AccountId>,
    #[doc = r" Optional posting-connection selection."]
    pub connection_id: Option<ConnectionId>,
    #[doc = r" Selects whole balanced journals where at least one posting has any selected asset."]
    #[doc = r" Report projection still receives every posting in each selected journal."]
    pub asset_ids: Vec<AssetId>,
    #[doc = r" Stable report-order continuation."]
    pub after: Option<JournalReportCursor>,
}

impl JournalReportQuery {
    #[doc = r" Validates the half-open range and report cursor shape."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-query errors for inverted ranges, excessive or unordered/duplicate asset filters, or malformed report cursor fields."]
    pub fn validate(&self) -> Result<(), ArtifactError> {
        if self
            .time_from
            .zip(self.time_to)
            .is_some_and(|(from, to)| from > to)
        {
            return Err(ArtifactError::InvalidQuery(
                "journal time range is inverted",
            ));
        }
        if self
            .asset_ids
            .iter()
            .zip(self.asset_ids.iter().skip(1))
            .any(|(previous, next)| previous >= next)
        {
            return Err(ArtifactError::InvalidQuery(
                "journal report assets must be sorted and unique",
            ));
        }
        if self.asset_ids.len() > MAX_JOURNAL_ASSET_FILTERS {
            return Err(ArtifactError::InvalidQuery(
                "journal report has too many asset filters",
            ));
        }
        if let Some(cursor) = &self.after
            && (cursor.query_digest.len() != 64
                || !is_lower_hex(&cursor.query_digest)
                || cursor.timestamp_nanos >= 1_000_000_000
                || cursor.journal_id.is_empty()
                || JournalId::new(&cursor.journal_id).is_err())
        {
            return Err(ArtifactError::InvalidQuery(
                "journal report cursor is malformed",
            ));
        }
        Ok(())
    }
}

#[doc = r" One bounded report-order page of whole journals and live metadata."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalReportPage {
    #[doc = r" Whole journals in `(timestamp, journal_id)` order."]
    pub items: Vec<JournalEvent>,
    #[doc = r" Continuation for the same report selection and metadata view."]
    pub next: Option<JournalReportCursor>,
}

#[doc = r" One request-position-preserving batch lookup result."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalBatchItem {
    #[doc = r" Requested journal identity, including duplicates."]
    pub requested_id: JournalId,
    #[doc = r" Matching event, or `None` for a miss."]
    pub event: Option<JournalEvent>,
}

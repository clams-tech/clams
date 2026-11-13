#![doc = r" Journal page queries, filters, order and read ceilings."]

use super::{
    AccountId, ArtifactError, AssetId, ConnectionId, DateTime, Deserialize, Generation, JournalId,
    Revision, Serialize, Utc, Uuid, is_lower_hex, uuid_serde,
};

#[doc = r" Maximum whole journals accepted by one read request."]
pub const MAX_JOURNAL_READ_JOURNALS: u64 = 10_000;
#[doc = r" Maximum posting rows accepted by one read request."]
pub const MAX_JOURNAL_READ_ROWS: u64 = 1_000_000;
#[doc = r" Maximum sorted unique asset identities accepted by one journal query."]
pub const MAX_JOURNAL_ASSET_FILTERS: usize = 64;

#[doc = r" Direction of chronological journal pages."]
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalPageOrder {
    #[doc = r" Oldest event first."]
    #[default]
    Ascending,
    #[doc = r" Newest event first."]
    Descending,
}

#[doc = r" An immutable-generation and live-metadata-bound keyset position."]
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct JournalPageCursor {
    #[doc = r" Root identity which issued the cursor."]
    #[serde(with = "uuid_serde")]
    pub root_id: Uuid,
    #[doc = r" Root incarnation which issued the cursor."]
    pub instance_epoch: Generation,
    #[doc = r" Journal generation which issued the cursor."]
    pub generation: Generation,
    #[doc = r" Live event metadata view revision."]
    pub metadata_revision: Revision,
    #[doc = r" Digest of all filters and requested order."]
    pub query_digest: String,
    #[doc = r" Last examined event timestamp seconds."]
    pub timestamp_seconds: i64,
    #[doc = r" Last examined event timestamp nanoseconds."]
    pub timestamp_nanos: u32,
    #[doc = r" Last examined event kind."]
    pub kind: String,
    #[doc = r" Last examined journal identity."]
    pub journal_id: String,
}

#[doc = r" Filters for one bounded chronological whole-journal page."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JournalPageQuery {
    #[doc = r" Inclusive lower timestamp bound."]
    pub time_from: Option<DateTime<Utc>>,
    #[doc = r" Exclusive upper timestamp bound."]
    pub time_to: Option<DateTime<Utc>>,
    #[doc = r" Exact immutable source kind."]
    pub kind: Option<String>,
    #[doc = r" At least one effective posting account must match."]
    pub account_id: Option<AccountId>,
    #[doc = r" At least one posting connection must match."]
    pub connection_id: Option<ConnectionId>,
    #[doc = r" Selects whole journals where at least one posting has any sorted unique asset."]
    pub asset_ids: Vec<AssetId>,
    #[doc = r" Every sorted unique exact tag must be attached."]
    pub tags: Vec<String>,
    #[doc = r" Unicode-case-insensitive substring in the event note."]
    pub note_contains: Option<String>,
    #[doc = r" Stable keyset continuation."]
    pub after: Option<JournalPageCursor>,
    #[doc = r" Chronological direction."]
    pub order: JournalPageOrder,
}

impl JournalPageQuery {
    #[doc = r" Validates range, exact filter, and cursor shapes."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid-query errors for inverted time ranges, empty filters, unordered/duplicate or excessive asset/tag filters, or malformed cursor identity/digests."]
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
        if self.kind.as_ref().is_some_and(String::is_empty)
            || self.note_contains.as_ref().is_some_and(String::is_empty)
            || self.tags.iter().any(String::is_empty)
        {
            return Err(ArtifactError::InvalidQuery("journal filter is empty"));
        }
        if self
            .tags
            .iter()
            .zip(self.tags.iter().skip(1))
            .any(|(previous, next)| previous >= next)
        {
            return Err(ArtifactError::InvalidQuery(
                "journal tags must be sorted and unique",
            ));
        }
        if self
            .asset_ids
            .iter()
            .zip(self.asset_ids.iter().skip(1))
            .any(|(previous, next)| previous >= next)
        {
            return Err(ArtifactError::InvalidQuery(
                "journal assets must be sorted and unique",
            ));
        }
        if self.kind.as_ref().is_some_and(|value| value.len() > 256)
            || self.tags.len() > super::MAX_EVENT_TAGS
            || self.asset_ids.len() > MAX_JOURNAL_ASSET_FILTERS
            || self
                .tags
                .iter()
                .any(|value| value.len() > super::MAX_EVENT_TAG_BYTES)
            || self
                .note_contains
                .as_ref()
                .is_some_and(|value| value.len() > super::MAX_EVENT_NOTE_BYTES)
        {
            return Err(ArtifactError::InvalidQuery(
                "journal filter exceeds its byte limit",
            ));
        }
        if self.after.as_ref().is_some_and(cursor_is_malformed) {
            return Err(ArtifactError::InvalidQuery("journal cursor is malformed"));
        }
        Ok(())
    }

    #[doc = r" Whether a journal's source kind and live event tags and note satisfy this query."]
    #[doc = r""]
    #[doc = r" Time, account, connection and asset filters are matched by the stored-journal read."]
    #[doc = r" Tags must already be sorted and unique, as [`Self::validate`] requires."]
    #[must_use]
    pub fn selects_event(
        &self,
        kind: &str,
        metadata: &crate::api::event_metadata::EventMetadata,
    ) -> bool {
        self.kind.as_ref().is_none_or(|wanted| wanted == kind)
            && self
                .tags
                .iter()
                .all(|tag| metadata.tags.binary_search(tag).is_ok())
            && self.note_contains.as_ref().is_none_or(|needle| {
                metadata.note.as_ref().is_some_and(|note| {
                    crate::api::event_metadata::normalize_event_note_search(note).contains(
                        &crate::api::event_metadata::normalize_event_note_search(needle),
                    )
                })
            })
    }
}

fn cursor_is_malformed(cursor: &JournalPageCursor) -> bool {
    cursor.query_digest.len() != 64
        || !is_lower_hex(&cursor.query_digest)
        || cursor.timestamp_nanos >= 1_000_000_000
        || cursor.kind.is_empty()
        || cursor.journal_id.is_empty()
        || JournalId::new(&cursor.journal_id).is_err()
}

#![doc = r" Journal page queries, filters, order and read ceilings."]

use crate::api::event_metadata::{EventMetadata, EventMetadataField, normalize_event_note_search};

use clams_ledger::Decimal;

use super::{
    AccountId, ArtifactError, AssetId, ConnectionId, Deserialize, Generation, JournalId, Revision,
    RootId, Serialize, Timestamp, is_lower_hex,
};

#[doc = r" Maximum whole journals accepted by one read request."]
pub const MAX_JOURNAL_READ_JOURNALS: u64 = 10_000;
#[doc = r" Maximum posting rows accepted by one read request."]
pub const MAX_JOURNAL_READ_ROWS: u64 = 1_000_000;
#[doc = r" Maximum sorted unique asset identities accepted by one journal query."]
pub const MAX_JOURNAL_ASSET_FILTERS: usize = 64;
#[doc = r" Maximum byte length of an event ID or search filter."]
const MAX_JOURNAL_SEARCH_BYTES: usize = 256;

#[doc = r" Direction of chronological journal pages."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalPageOrder {
    #[doc = r" Oldest event first."]
    #[default]
    Ascending,
    #[doc = r" Newest event first."]
    Descending,
}

#[doc = r" How a journal query treats events marked excluded in event metadata."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalExcludedFilter {
    #[doc = r" Include both excluded and non-excluded events."]
    #[default]
    Include,
    #[doc = r" Omit excluded events."]
    Exclude,
    #[doc = r" Keep only excluded events."]
    Only,
}

#[doc = r" An immutable-generation and live-metadata-bound keyset position."]
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct JournalPageCursor {
    #[doc = r" Root identity which issued the cursor."]
    pub root_id: RootId,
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
    pub time_from: Option<Timestamp>,
    #[doc = r" Exclusive upper timestamp bound."]
    pub time_to: Option<Timestamp>,
    #[doc = r" Exact immutable source kind."]
    pub kind: Option<String>,
    #[doc = r" Exact immutable source kinds to exclude."]
    pub exclude_kinds: Vec<String>,
    #[doc = r" At least one effective posting account must match."]
    pub account_id: Option<AccountId>,
    #[doc = r" At least one posting connection must match."]
    pub connection_id: Option<ConnectionId>,
    #[doc = r" Selects whole journals where at least one posting has any sorted unique asset."]
    pub asset_ids: Vec<AssetId>,
    #[doc = r" Every sorted unique exact tag must be attached."]
    pub tags: Vec<String>,
    #[doc = r" At least one sorted unique exact tag must be attached when non-empty."]
    pub tags_any: Vec<String>,
    #[doc = r" Every sorted unique metadata field must be present on the source event."]
    pub has_fields: Vec<EventMetadataField>,
    #[doc = r" Whether excluded events are included, omitted or exclusively selected."]
    pub excluded: JournalExcludedFilter,
    #[doc = r" Exact source event identity to match."]
    pub event_id: Option<String>,
    #[doc = r" Unicode-case-insensitive substring in the event note."]
    pub note_contains: Option<String>,
    #[doc = r" Case-insensitive substring matching event ID, journal ID, note or any tag."]
    pub search: Option<String>,
    #[doc = r" Inclusive minimum posting amount in native asset units."]
    pub min_amount: Option<Decimal>,
    #[doc = r" Inclusive maximum posting amount in native asset units."]
    pub max_amount: Option<Decimal>,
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
        self.validate_range_and_emptiness()?;
        self.validate_ordering()?;
        self.validate_bounds()?;
        if self.after.as_ref().is_some_and(cursor_is_malformed) {
            return Err(ArtifactError::InvalidQuery("journal cursor is malformed"));
        }
        Ok(())
    }

    fn validate_range_and_emptiness(&self) -> Result<(), ArtifactError> {
        if self
            .time_from
            .zip(self.time_to)
            .is_some_and(|(from, to)| from > to)
        {
            return Err(ArtifactError::InvalidQuery(
                "journal time range is inverted",
            ));
        }
        if self.min_amount.is_some_and(Decimal::is_sign_negative)
            || self.max_amount.is_some_and(Decimal::is_sign_negative)
        {
            return Err(ArtifactError::InvalidQuery(
                "journal amount filter must not be negative",
            ));
        }
        if self
            .min_amount
            .zip(self.max_amount)
            .is_some_and(|(min, max)| min > max)
        {
            return Err(ArtifactError::InvalidQuery(
                "journal amount range is inverted",
            ));
        }
        let empty = self.kind.as_ref().is_some_and(String::is_empty)
            || self.note_contains.as_ref().is_some_and(String::is_empty)
            || self.event_id.as_ref().is_some_and(String::is_empty)
            || self.search.as_ref().is_some_and(String::is_empty)
            || self.tags.iter().any(String::is_empty)
            || self.tags_any.iter().any(String::is_empty);
        if empty {
            return Err(ArtifactError::InvalidQuery("journal filter is empty"));
        }
        Ok(())
    }

    fn validate_ordering(&self) -> Result<(), ArtifactError> {
        if !is_strictly_ascending(&self.tags) || !is_strictly_ascending(&self.tags_any) {
            return Err(ArtifactError::InvalidQuery(
                "journal tags must be sorted and unique",
            ));
        }
        if !is_strictly_ascending(&self.asset_ids) {
            return Err(ArtifactError::InvalidQuery(
                "journal assets must be sorted and unique",
            ));
        }
        if !is_strictly_ascending(&self.has_fields) {
            return Err(ArtifactError::InvalidQuery(
                "journal metadata fields must be sorted and unique",
            ));
        }
        Ok(())
    }

    fn validate_bounds(&self) -> Result<(), ArtifactError> {
        let oversized = self.kind.as_ref().is_some_and(|value| value.len() > 256)
            || self
                .event_id
                .as_ref()
                .is_some_and(|value| value.len() > MAX_JOURNAL_SEARCH_BYTES)
            || self
                .search
                .as_ref()
                .is_some_and(|value| value.len() > MAX_JOURNAL_SEARCH_BYTES)
            || self.tags.len() > super::MAX_EVENT_TAGS
            || self.tags_any.len() > super::MAX_EVENT_TAGS
            || self.asset_ids.len() > MAX_JOURNAL_ASSET_FILTERS
            || self
                .tags
                .iter()
                .chain(self.tags_any.iter())
                .any(|value| value.len() > super::MAX_EVENT_TAG_BYTES)
            || self
                .note_contains
                .as_ref()
                .is_some_and(|value| value.len() > super::MAX_EVENT_NOTE_BYTES);
        if oversized {
            return Err(ArtifactError::InvalidQuery(
                "journal filter exceeds its byte limit",
            ));
        }
        Ok(())
    }

    #[doc = r" Whether a journal's identity, source kind and live event metadata satisfy this query."]
    #[doc = r""]
    #[doc = r" Time, account, connection and asset filters are matched by the stored-journal read."]
    #[doc = r" Tags and metadata fields must already be sorted and unique, as [`Self::validate`] requires."]
    #[must_use]
    pub fn selects_event(&self, journal_id: &str, kind: &str, metadata: &EventMetadata) -> bool {
        self.selects_event_with_details(
            journal_id,
            kind,
            metadata,
            &clams_journal::JournalSourceDetails::default(),
        )
    }

    #[doc = r" Returns whether a candidate journal with source details and live metadata matches."]
    #[must_use]
    pub fn selects_event_with_details(
        &self,
        journal_id: &str,
        kind: &str,
        metadata: &EventMetadata,
        details: &clams_journal::JournalSourceDetails,
    ) -> bool {
        self.kind.as_ref().is_none_or(|wanted| wanted == kind)
            && !self.exclude_kinds.iter().any(|excluded| excluded == kind)
            && self
                .event_id
                .as_deref()
                .is_none_or(|wanted| wanted == metadata.event_id.as_str())
            && matches_excluded(self.excluded, metadata.excluded)
            && self
                .tags
                .iter()
                .all(|tag| metadata.tags.binary_search(tag).is_ok())
            && (self.tags_any.is_empty()
                || self
                    .tags_any
                    .iter()
                    .any(|tag| metadata.tags.binary_search(tag).is_ok()))
            && self
                .has_fields
                .iter()
                .all(|field| has_metadata_field(metadata, *field))
            && matches_note(self.note_contains.as_deref(), metadata)
            && matches_search(self.search.as_deref(), journal_id, metadata, details)
    }
}

fn is_strictly_ascending<T: Ord>(values: &[T]) -> bool {
    values
        .iter()
        .zip(values.iter().skip(1))
        .all(|(previous, next)| previous < next)
}

const fn matches_excluded(filter: JournalExcludedFilter, excluded: bool) -> bool {
    match filter {
        JournalExcludedFilter::Include => true,
        JournalExcludedFilter::Exclude => !excluded,
        JournalExcludedFilter::Only => excluded,
    }
}

fn has_metadata_field(metadata: &EventMetadata, field: EventMetadataField) -> bool {
    match field {
        EventMetadataField::Note => metadata.note.is_some(),
        EventMetadataField::Tag => !metadata.tags.is_empty(),
        EventMetadataField::Excluded => metadata.excluded,
        EventMetadataField::Rate => metadata.btc_fiat_override.is_some(),
        EventMetadataField::Treatment => metadata.tax_treatment.is_some(),
        EventMetadataField::Custody => metadata.custody.is_some(),
        EventMetadataField::Account => !metadata.account_adjustments.is_empty(),
    }
}

fn matches_note(needle: Option<&str>, metadata: &EventMetadata) -> bool {
    needle.is_none_or(|needle| {
        metadata.note.as_ref().is_some_and(|note| {
            normalize_event_note_search(note).contains(&normalize_event_note_search(needle))
        })
    })
}

fn matches_search(
    needle: Option<&str>,
    journal_id: &str,
    metadata: &EventMetadata,
    details: &clams_journal::JournalSourceDetails,
) -> bool {
    let Some(needle) = needle else {
        return true;
    };
    let lower = needle.to_lowercase();
    if matches_identifier_search(&lower, metadata.event_id.as_str())
        || matches_identifier_search(&lower, journal_id)
    {
        return true;
    }
    if metadata.tags.iter().any(|tag| tag.contains(&lower)) {
        return true;
    }
    if details
        .payment_hash
        .as_deref()
        .is_some_and(|text| is_hex_search(&lower) && text.to_lowercase().contains(&lower))
        || details
            .counterparty_address
            .as_deref()
            .is_some_and(|text| text.to_lowercase().starts_with(&lower))
    {
        return true;
    }
    let normalized = normalize_event_note_search(needle);
    if details
        .memo
        .as_deref()
        .filter(|text| !is_raw_lightning_invoice(text))
        .is_some_and(|text| normalize_event_note_search(text).contains(&normalized))
        || details
            .label
            .as_deref()
            .is_some_and(|text| normalize_event_note_search(text).contains(&normalized))
    {
        return true;
    }
    metadata
        .note
        .as_ref()
        .is_some_and(|note| normalize_event_note_search(note).contains(&normalized))
}

fn matches_identifier_search(lower_needle: &str, id: &str) -> bool {
    let lower_id = id.to_lowercase();
    if lower_id == lower_needle || lower_id.starts_with(lower_needle) {
        return true;
    }
    is_hex_search(lower_needle)
        && lower_id
            .rsplit(':')
            .next()
            .is_some_and(|tail| tail.len() == 64 && tail.contains(lower_needle))
}

fn is_hex_search(lower: &str) -> bool {
    lower.len() >= 4 && lower.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_raw_lightning_invoice(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.contains(char::is_whitespace) || trimmed.len() < 32 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("lnbc")
        || lower.starts_with("lntb")
        || lower.starts_with("lnbcrt")
        || lower.starts_with("lno1")
}

fn cursor_is_malformed(cursor: &JournalPageCursor) -> bool {
    cursor.query_digest.len() != 64
        || !is_lower_hex(&cursor.query_digest)
        || cursor.timestamp_nanos >= 1_000_000_000
        || cursor.kind.is_empty()
        || cursor.journal_id.is_empty()
        || JournalId::new(&cursor.journal_id).is_err()
}

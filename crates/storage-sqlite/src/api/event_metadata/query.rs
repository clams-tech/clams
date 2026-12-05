#![doc = "Filter, summary, prune and connection-deletion-impact types for event metadata."]

use clams_ledger::{ConnectionId, JournalId, Revision};
use serde::{Deserialize, Serialize};

use super::EventMetadata;

#[doc = "Whether a stored event metadata record currently matches a retained source event."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventMetadataStatus {
    #[doc = "The event is named by a published journal, statement head or accounting issue."]
    Attached,
    #[doc = "No published journal, statement head or accounting issue currently names the event."]
    Orphaned,
}

impl EventMetadataStatus {
    #[doc = "Lowercase display spelling of this attachment status."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Attached => "attached",
            Self::Orphaned => "orphaned",
        }
    }
}

#[doc = "One kind of user-authored metadata carried on an event."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventMetadataField {
    #[doc = "A free-text note."]
    Note,
    #[doc = "One or more normalized tags."]
    Tag,
    #[doc = "The report exclusion flag."]
    Excluded,
    #[doc = "A manual BTC-fiat valuation override."]
    Rate,
    #[doc = "A user-declared tax treatment."]
    Treatment,
    #[doc = "An event-level third-party custody classification."]
    Custody,
    #[doc = "One or more posting-line account remaps."]
    Account,
}

impl EventMetadataField {
    #[doc = "Lowercase display spelling of this metadata field."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Tag => "tag",
            Self::Excluded => "excluded",
            Self::Rate => "rate",
            Self::Treatment => "treatment",
            Self::Custody => "custody",
            Self::Account => "account",
        }
    }
}

#[doc = "Selection filters for paging saved event metadata records."]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EventMetadataFilter {
    #[doc = "Keep only attached or only orphaned records; `None` returns both."]
    pub status: Option<EventMetadataStatus>,
    #[doc = "Require every supplied normalized tag."]
    pub tags: Vec<String>,
    #[doc = "Require every supplied metadata field to be present."]
    pub fields: Vec<EventMetadataField>,
    #[doc = "Keep only records attached to a journal or issue referencing this connection."]
    pub connection_id: Option<ConnectionId>,
    #[doc = "Case-insensitive substring that the event note must contain."]
    pub note_contains: Option<String>,
}

#[doc = "One event metadata record paired with its attachment status and published journal IDs."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EventMetadataEntry {
    #[doc = "Saved or empty live metadata for the event."]
    pub metadata: EventMetadata,
    #[doc = "Whether a retained source event currently matches this metadata."]
    pub status: EventMetadataStatus,
    #[doc = "Associated journal IDs from the latest published generation, in ID order."]
    pub journal_ids: Vec<JournalId>,
}

#[doc = "Exact counts of saved event metadata records in the book."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct EventMetadataCounts {
    #[doc = "Total saved non-empty event metadata records."]
    pub total: u64,
    #[doc = "Records matching a retained source event."]
    pub attached: u64,
    #[doc = "Records with no retained source event."]
    pub orphaned: u64,
}

#[doc = "Result of pruning orphaned event metadata records."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PruneOrphansOutcome {
    #[doc = "Root revision after commit, or the current revision on dry run or no-op."]
    pub revision: Revision,
    #[doc = "Orphaned records removed, or that would be removed on a dry run, in event-ID order."]
    pub removed: Vec<EventMetadata>,
}

#[doc = "Human-authored book state linked to a connection before deletion."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct ConnectionDeletionImpact {
    #[doc = "Saved event metadata records referencing journals or issues of this connection."]
    pub affected_metadata_events: u64,
    #[doc = "Whether the connection has a saved connection policy that deletion will remove."]
    pub has_connection_policy: bool,
    #[doc = "Saved transfer links referencing a journal posted on this connection."]
    pub affected_transfer_links: u64,
}

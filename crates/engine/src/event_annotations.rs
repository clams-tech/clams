#![doc = "Revisioned source-event annotations, exclusion, manual valuation and per-line account decisions, with orphan detection."]

use clams_ledger::{AccountId, JournalId, LineId, Revision, Timestamp};
use clams_source::EventId;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::event_metadata::{
    EventBtcFiatOverride, EventCustody, EventMetadata, EventNote, EventTag, EventTaxTreatment,
};
use thiserror::Error;

use crate::JournalReadError;

mod account;
mod bip329;
mod custody;
mod edit;
mod orphans;
mod plan;
mod prune;
mod read;
mod tags;
mod target;

pub use bip329::{
    Bip329FormatError, Bip329ImportOptions, Bip329ImportSummary, Bip329OverwritePolicy,
    Bip329ParseError, ParsedBip329Labels, extract_onchain_txid, format_bip329_tx_line,
    parse_bip329_jsonl,
};
pub use orphans::OrphanedEventMetadataPage;
pub use prune::PruneMode;

#[doc = "One change to an event's annotations, exclusion, valuation or per-line account decisions."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EventAnnotationEdit {
    #[doc = r" Attaches a tag; a tag already attached leaves the record unchanged."]
    AddTag(EventTag),
    #[doc = r" Detaches a tag; a tag not attached leaves the record unchanged."]
    RemoveTag(EventTag),
    #[doc = r" Replaces the note; an identical note leaves the record unchanged."]
    SetNote(EventNote),
    #[doc = r" Removes the note; an absent note leaves the record unchanged."]
    ClearNote,
    #[doc = "Excludes or includes every journal produced by the retained source event."]
    SetExcluded(bool),
    #[doc = "Sets the positive BTC-fiat price used by lots when the report's currency pair matches."]
    SetBtcFiatRate(EventBtcFiatOverride),
    #[doc = "Removes the event's manual BTC-fiat valuation, including on stored orphan decisions."]
    ClearBtcFiatRate,
    #[doc = "Sets a tax treatment override (non-realization, write-off, or carryover basis)."]
    SetTaxTreatment(EventTaxTreatment),
    #[doc = "Removes the event's tax treatment override, including on stored orphan decisions."]
    ClearTaxTreatment,
    #[doc = "Sets an event-level third-party custody classification evaluated over the event's journals."]
    SetCustody(EventCustody),
    #[doc = "Removes the event's third-party custody classification, including on stored orphan decisions."]
    ClearCustody,
    #[doc = r" Re-accounts one posting line to a live chart account; the same account leaves the"]
    #[doc = r" record unchanged."]
    SetAccount {
        #[doc = "Journal containing the posting within this event."]
        journal_id: JournalId,
        #[doc = r" Posting line of the journal that is re-accounted."]
        line_id: LineId,
        #[doc = r" Live chart account the line is reported under."]
        account_id: AccountId,
        #[doc = r" Caller-supplied time at which the user made the decision."]
        changed_at: Timestamp,
    },
    #[doc = r" Removes the override of one posting line; a line without one leaves the record unchanged."]
    ClearAccount {
        #[doc = "Journal containing the posting within this event."]
        journal_id: JournalId,
        #[doc = "Posting whose override is removed."]
        line_id: LineId,
    },
    #[doc = r" Removes every posting-line account override on this event, including on orphans."]
    ClearAllAccounts,
    #[doc = r" Removes every saved metadata field on this event, including on orphans."]
    ClearAll,
}

impl EventAnnotationEdit {
    pub(crate) const fn needs_retained_event(&self, has_stored_metadata: bool) -> bool {
        match self {
            Self::AddTag(_)
            | Self::SetNote(_)
            | Self::SetAccount { .. }
            | Self::SetExcluded(true)
            | Self::SetBtcFiatRate(_)
            | Self::SetTaxTreatment(_)
            | Self::SetCustody(_) => true,
            Self::RemoveTag(_) => !has_stored_metadata,
            Self::ClearNote
            | Self::ClearAccount { .. }
            | Self::ClearAllAccounts
            | Self::ClearAll
            | Self::SetExcluded(false)
            | Self::ClearBtcFiatRate
            | Self::ClearTaxTreatment
            | Self::ClearCustody => false,
        }
    }
}

#[doc = "An edit of one event's annotations, exclusion, manual valuation or account decisions."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct EventAnnotationRequest {
    #[doc = r" Stable retained event identity the annotation belongs to."]
    pub event_id: EventId,
    #[doc = r" The change to make."]
    pub edit: EventAnnotationEdit,
}

impl EventAnnotationRequest {
    #[doc = "Creates a single event annotation edit request."]
    #[must_use]
    pub const fn new(event_id: EventId, edit: EventAnnotationEdit) -> Self {
        Self { event_id, edit }
    }
}

#[doc = "Multiple edits applied atomically to one event's metadata in order."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct EventAnnotationBatchRequest {
    #[doc = r" Stable event identity whose metadata is edited."]
    pub event_id: EventId,
    #[doc = r" Ordered edits applied as one replacement."]
    pub edits: Vec<EventAnnotationEdit>,
}

impl EventAnnotationBatchRequest {
    #[doc = "Creates an atomic batch event annotation request."]
    #[must_use]
    pub const fn new(event_id: EventId, edits: Vec<EventAnnotationEdit>) -> Self {
        Self { event_id, edits }
    }
}

#[doc = "The validated proposed event record and whether applying it would change durable metadata."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct EventAnnotationPlan {
    #[doc = "Whether the proposed record differs from the current record."]
    pub changed: bool,
    #[doc = "Proposed record, including the next revision for an edit that changes it."]
    pub metadata: EventMetadata,
}

#[doc = r" Result of a validated annotation edit."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub enum EventAnnotationOutcome {
    #[doc = r" The record changed; `metadata` is the committed replacement."]
    Applied {
        #[doc = r" Root revision after the commit."]
        revision: Revision,
        #[doc = r" Committed live metadata, with its new revision."]
        metadata: EventMetadata,
    },
    #[doc = r" The edit already held; nothing was written and the revision is unchanged."]
    Unchanged {
        #[doc = r" Current live metadata."]
        metadata: EventMetadata,
    },
}

#[doc = r" Failure to read or edit event annotations."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum EventAnnotationError {
    #[doc = r" Storage rejected the read or write, including bound violations."]
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[doc = r" The active generation could not be read."]
    #[error(transparent)]
    JournalRead(#[from] JournalReadError),
    #[doc = "The edit requires a retained source-backed event or an existing stored annotation to remove."]
    #[error(
        "event `{0}` is not retained with a stable source identity; use an event ID from a journal or issue; existing annotations can still be removed"
    )]
    EventAbsent(EventId),
    #[doc = r" The journal has no posting line with this identity."]
    #[error("journal `{journal}` has no posting line `{line}`")]
    LineAbsent {
        #[doc = r" Journal that was edited."]
        journal: JournalId,
        #[doc = r" Line the override names."]
        line: LineId,
    },
    #[doc = r" The override target is not a live chart account."]
    #[error("account {0} is not a live chart account")]
    AccountNotLive(AccountId),
    #[doc = r" A carryover-basis acquisition timestamp is later than the annotated event."]
    #[error(
        "carryover acquired-at ({acquired_at}) cannot be later than event timestamp ({event_at})"
    )]
    InvalidCarryoverDate {
        #[doc = r" Supplied carryover acquisition timestamp."]
        acquired_at: Timestamp,
        #[doc = r" Timestamp of the annotated event."]
        event_at: Timestamp,
    },
    #[doc = r" The event's state cannot be classified as third-party custody."]
    #[error("event `{event}` cannot be classified as third-party custody: {reason}")]
    UnsupportedCustodialEvent {
        #[doc = r" Event that was rejected."]
        event: EventId,
        #[doc = r" Specific reason the event is ineligible."]
        reason: String,
    },
    #[doc = r" A supplied account is not allowed for the requested custodial role."]
    #[error("account {account_id} cannot be used as {expected}")]
    InvalidCustodialAccount {
        #[doc = r" Live account that failed role validation."]
        account_id: AccountId,
        #[doc = r" Human-readable requirement for the custodial role."]
        expected: &'static str,
    },
    #[doc = r" The journal's postings or state cannot be classified as third-party custody."]
    #[error("journal `{journal}` cannot be classified as third-party custody: {reason}")]
    UnsupportedCustodialJournal {
        #[doc = r" Journal that was rejected."]
        journal: JournalId,
        #[doc = r" Specific reason the journal is ineligible."]
        reason: String,
    },
}


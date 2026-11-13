#![doc = r" Journal count summaries and posting projections."]

use super::{
    AccountId, ConnectionId, DateTime, EventBtcFiatOverride, JournalId, JournalPageCursor, Posting,
    Utc,
};

#[doc = r" Exact grouped counts for a query."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalCountSummary {
    #[doc = r" Distinct matching journals."]
    pub total: u64,
    #[doc = r" Exact counts ordered by kind."]
    pub by_kind: Vec<JournalKindCount>,
    #[doc = r" Exact counts ordered by connection identity."]
    pub by_connection: Vec<JournalConnectionCount>,
    #[doc = r" Exact counts ordered by connection identity and immutable kind."]
    pub by_connection_kind: Vec<JournalConnectionKindCount>,
}

#[doc = r" Exact distinct journal count for one immutable kind."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalKindCount {
    #[doc = r" Immutable source kind."]
    pub kind: String,
    #[doc = r" Distinct matching journals of this kind."]
    pub count: u64,
}

#[doc = r" Exact distinct journal count for one posting connection."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JournalConnectionCount {
    #[doc = r" Posting connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Distinct matching journals having that connection."]
    pub count: u64,
}

#[doc = r" Exact distinct journal count for one posting connection and immutable kind."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalConnectionKindCount {
    #[doc = r" Posting connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Immutable source kind."]
    pub kind: String,
    #[doc = r" Distinct matching journals having that connection and kind."]
    pub count: u64,
}

#[doc = r" A narrow posting projection for streaming report calculations."]
#[doc = r" Selection and row counts cover whole journals and full live metadata. An asset"]
#[doc = r" selection chooses journals; it does not remove other posting rows from them."]
#[doc = r" This differs from raw artifact visitors whose asset predicate is a row filter."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalPostingProjection {
    #[doc = r" Journal identity."]
    pub journal_id: JournalId,
    #[doc = r" Journal timestamp."]
    pub timestamp: DateTime<Utc>,
    #[doc = r" Immutable source kind."]
    pub kind: String,
    #[doc = r" One exact posting line."]
    pub posting: Posting,
    #[doc = r" Effective account after applying the live line adjustment, when present."]
    pub effective_account_id: AccountId,
    #[doc = r" Live event exclusion state."]
    pub excluded: bool,
    #[doc = r" Exact live BTC-fiat override available to valuation policy."]
    pub btc_fiat_override: Option<EventBtcFiatOverride>,
}

#[doc = r" One bounded chronological posting page for report consumers."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalPostingPage {
    #[doc = r" Posting rows ordered by journal chronology then stable line ID."]
    pub items: Vec<JournalPostingProjection>,
    #[doc = r" Whole-journal continuation. Pages never split a journal."]
    pub next: Option<JournalPageCursor>,
}

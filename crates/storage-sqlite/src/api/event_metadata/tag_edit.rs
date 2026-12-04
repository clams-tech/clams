#![doc = "Book-wide tag edits: renaming or deleting one tag across every event membership."]

use super::EventTag;

#[doc = "A change to every membership of one tag, applied in one transaction."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EventTagEdit {
    #[doc = "Moves every membership of `from` to `to`; events already carrying `to` keep one membership."]
    Rename {
        #[doc = "Tag whose memberships move."]
        from: EventTag,
        #[doc = "Tag the memberships move to."]
        to: EventTag,
    },
    #[doc = "Removes the tag from every event, including stored orphans."]
    Delete(EventTag),
}

#[doc = "Events a book-wide tag edit changed, or would change under a dry run."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EventTagEditCounts {
    #[doc = "Events whose tag memberships changed; zero means nothing was written."]
    pub events: u64,
    #[doc = "Renamed events that already carried the new tag, so their two memberships became one."]
    pub merged: u64,
}

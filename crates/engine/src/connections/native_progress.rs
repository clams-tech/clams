#![doc = r" Step outcome shared by the native-archive families that resume from stored cursors."]

use serde::Serialize;

#[doc = r" Safe outcome of at most one network fetch and checkpoint."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeSyncProgress {
    #[doc = r" One page was fetched and committed; more pages may remain."]
    Advanced,
    #[doc = r" The traversal reached its cursor, the end of history, or the configured page bound."]
    TraversedPartial,
    #[doc = r" The next page needs runtime-only credential and trust access before fetching."]
    NetworkRequired,
    #[doc = r" Cancellation was observed at a safe step boundary."]
    Cancelled,
}

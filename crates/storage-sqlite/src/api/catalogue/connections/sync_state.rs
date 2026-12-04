#![doc = r" Connection-local interpretation of provider sync progress."]

use crate::api::catalogue::{Deserialize, Serialize};

#[doc = r" Connection-local interpretation of a provider sync run."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ConnectionSyncState {
    #[doc = r" Provider work remains eligible for traversal."]
    Running,
    #[doc = r" The configured source was traversed to its end; an archive that holds a traversed sync is complete history."]
    TraversedPartial,
}

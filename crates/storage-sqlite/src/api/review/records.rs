#![doc = r" Review cursor and identity bounds."]

use super::{Deserialize, Revision, Serialize, Uuid};

#[doc = r" Maximum identity length for issues."]
pub const MAX_REVIEW_ID_BYTES: usize = 4096;
#[doc = r" Cursor pinned to one root, committed revision, and issue collection/query."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewCursor<K> {
    #[doc = r" Root identity."]
    #[serde(with = "crate::api::uuid_serde")]
    pub root_id: Uuid,
    #[doc = r" Economic source/invalidation revision; page traversals must retain one read view."]
    pub revision: Revision,
    #[doc = r" Query discriminator; cursors cannot cross issue collections."]
    pub collection: String,
    #[doc = r" Last returned stable key."]
    pub after: K,
}

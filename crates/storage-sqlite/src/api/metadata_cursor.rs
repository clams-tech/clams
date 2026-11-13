#![doc = r" The cursor of a metadata page."]

use super::{Deserialize, Revision, Serialize, Uuid, uuid_serde};

#[doc = r" Revision-bound keyset cursor for metadata tag lookup."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MetadataCursor {
    #[doc = r" Root identity which issued the cursor."]
    #[serde(with = "uuid_serde")]
    pub root_id: Uuid,
    #[doc = r" Root revision represented by the page."]
    pub data_revision: Revision,
    #[doc = r" Exact tag represented by the page."]
    pub tag: String,
    #[doc = r" Last returned metadata identity."]
    pub last_id: String,
}

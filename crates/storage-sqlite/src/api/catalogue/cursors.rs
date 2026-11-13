#![doc = r" Pagination cursors for the account and asset catalogue."]

use super::{Deserialize, Revision, Serialize};

#[doc = r" Stable order/identity continuation bound to a committed root revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AccountCursor {
    #[doc = r" Storage root whose committed account page produced this cursor."]
    pub root_id: String,
    #[doc = r" Root data revision of the committed account snapshot."]
    pub data_revision: Revision,
    #[doc = r" Last account display order emitted by the page."]
    pub order: i64,
    #[doc = r" Last account identity tie-breaker at the cursor position."]
    pub after_id: String,
}
#[doc = r" Stable code/identity continuation bound to a committed root revision."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AssetCursor {
    #[doc = r" Storage root whose committed asset page produced this cursor."]
    pub root_id: String,
    #[doc = r" Root data revision of the committed asset snapshot."]
    pub data_revision: Revision,
    #[doc = r" Last canonical asset code."]
    pub canonical_code: String,
    #[doc = r" Last asset identity tie-breaker."]
    pub after_id: String,
}

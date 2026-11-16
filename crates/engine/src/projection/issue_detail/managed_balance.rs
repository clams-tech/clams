#![doc = r" Retained detail of managed-balance review issues."]

use serde::{Deserialize, Serialize};

#[doc = r" A plugin connection's managed-balance activity with accounting unknowns the accountant must resolve."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedBalanceReview {
    #[doc = r" The provider's identifier of the activity."]
    pub provider_id: String,
    #[doc = r" Each unknown as a readable reason, in a stable order."]
    pub reasons: Vec<String>,
}

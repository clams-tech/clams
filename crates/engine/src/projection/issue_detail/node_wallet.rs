#![doc = r" Retained detail of node-wallet Bitcoin review issues."]

use serde::{Deserialize, Serialize};

#[doc = r" A node-wallet decision that stopped for review instead of posting, with the"]
#[doc = r" diagnostic detail the decision retained."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NodeReview {
    #[doc = r" Stable review code."]
    pub code: String,
    #[doc = r" Retained node diagnostic text, such as the evidence that was missing."]
    pub detail: String,
}

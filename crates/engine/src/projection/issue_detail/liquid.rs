#![doc = r" Retained detail of Liquid review issues."]

use serde::{Deserialize, Serialize};

#[doc = r" A Liquid transaction the process stopped on for review."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LiquidReview {
    #[doc = r" Displayed transaction identifier."]
    pub txid: String,
    #[doc = r" Readable review reason."]
    pub detail: String,
}

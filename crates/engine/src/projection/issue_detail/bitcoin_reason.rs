#![doc = r" Typed reasons retained with each Bitcoin archive outcome that did not post."]

mod reason;
mod review;
pub(crate) use review::{
    ConclusionReason, LifecycleRoutingReview, NodeWalletReviews, RoutingReview,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::ProjectionError;
use super::DecodeCause;
pub use reason::{OutcomeReason, ReasonCode};

#[doc = r" One input spend finding that holds a transaction for review."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpendIssue {
    #[doc = r" The spending transaction set of a previous output is missing."]
    MissingInputSet {
        #[doc = r" Spent previous output."]
        previous_output: String,
    },
    #[doc = r" The source cannot say whether its spend lookup is complete."]
    UnknownCompleteness {
        #[doc = r" Spent previous output."]
        previous_output: String,
    },
    #[doc = r" The spend lookup omits the transaction being interpreted."]
    MissingCurrentTransaction {
        #[doc = r" Spent previous output."]
        previous_output: String,
        #[doc = r" Transaction the lookup should have named."]
        txid: String,
    },
    #[doc = r" Several transactions spend the same previous output."]
    ConflictingSpends {
        #[doc = r" Spent previous output."]
        previous_output: String,
        #[doc = r" Competing spending transactions."]
        candidates: Vec<String>,
    },
}

#[doc = r" Decodes the retained `reason` of an outcome with `disposition` into its typed and readable forms."]
#[doc = r""]
#[doc = r" A null reason has neither. A failed outcome retains its failure text."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a reason that matches no retained reason shape, withholding the decoder's values."]
pub(super) fn decode(
    disposition: &str,
    reason: &Value,
) -> Result<(Option<ConclusionReason>, Vec<OutcomeReason>), ProjectionError> {
    if reason.is_null() {
        return Ok((None, Vec::new()));
    }
    let typed = if disposition == "failed" {
        serde_json::from_value(reason.clone()).map(ConclusionReason::Failed)
    } else {
        serde_json::from_value(reason.clone())
    }
    .map_err(|source| ProjectionError::InvalidRequestCause {
        reason: "Bitcoin outcome reason matches no retained reason shape",
        source: Box::new(DecodeCause::new(source)),
    })?;
    Ok((Some(typed), reason::reasons(reason.clone())))
}


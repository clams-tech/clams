#![doc = r" Presentation of node-wallet Bitcoin review issues."]

use clams_engine::issue_detail::NodeReview;

use super::presented::Presented;
use crate::storage::CliResult;

pub(super) fn present(review: &NodeReview) -> CliResult<Presented> {
    Ok(Presented::tagged("node_review", review)?
        .field("Code", &review.code)
        .field("Retained detail", &review.detail))
}

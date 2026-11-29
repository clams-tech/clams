#![doc = r" Readable and structured presentation of one decoded issue detail."]

mod bitcoin;
mod node;
mod presented;
mod reason;
mod records;

use clams_engine::issue_detail::IssueDetail;

use crate::storage::CliResult;
pub(super) use presented::Presented;
pub(super) use reason::summary;

pub(super) fn present(detail: &IssueDetail) -> CliResult<Presented> {
    match detail {
        IssueDetail::NodeWallet(detail) => node::present(detail),
        IssueDetail::Bitcoin(detail) => bitcoin::present(detail),
        IssueDetail::Liquid(detail) => bitcoin::liquid(detail),
        IssueDetail::ArchivedLightning(detail) => records::archived(detail),
        IssueDetail::StatementReview(review) => Ok(Presented::new(
            "statement_review",
            serde_json::json!({"detail_kind": "statement_review", "reason": review.reason}),
        )),
        IssueDetail::ManagedBalance(review) => Ok(Presented::new(
            "managed_balance_review",
            serde_json::json!({
                "detail_kind": "managed_balance_review",
                "provider_id": review.provider_id,
                "reasons": review.reasons,
            }),
        )),
        IssueDetail::MetadataReview(review) => Ok(Presented::new(
            "metadata_review",
            serde_json::json!({
                "detail_kind": "metadata_review",
                "metadata_review": review.metadata_review,
                "journal_id": review.journal_id,
                "event_id": review.event_id,
                "line_id": review.line_id,
                "reason": review.reason,
            }),
        )),
    }
}

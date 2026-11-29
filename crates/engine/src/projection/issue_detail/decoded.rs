#![doc = r" Decoding one retained build issue into its typed detail."]

use clams_storage_sqlite::api::JournalIssue;
use serde::Deserialize;

use super::super::ProjectionError;
use super::{
    ArchivedLightningIssue, BitcoinOutcome, DecodeCause, LiquidReview, MANAGED_BALANCE_REVIEW_KIND,
    ManagedBalanceReview, NodeReview, RetainedBitcoinOutcome, STATEMENT_REVIEW_KIND,
};

#[doc = r" Reason a statement event needs review."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatementReview {
    #[doc = r" Readable review reason."]
    pub reason: String,
}

#[doc = r" Reason saved event metadata (a stale line override or incompatible custody) needs review."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct MetadataReview {
    #[doc = r" Specific metadata review category (`stale_account_adjustment` or `incompatible_custody`)."]
    pub metadata_review: String,
    #[doc = r" Journal whose current lines conflict with the saved metadata."]
    pub journal_id: String,
    #[doc = r" Source event holding the saved metadata."]
    pub event_id: String,
    #[doc = r" Absent posting line ID when `metadata_review` is `stale_account_adjustment`."]
    #[serde(default)]
    pub line_id: Option<String>,
    #[doc = r" Readable explanation and recovery action."]
    pub reason: String,
}

#[doc = r" Typed detail of one retained build issue, grouped by the subsystem that raised it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum IssueDetail {
    #[doc = r" A node-wallet Bitcoin review."]
    NodeWallet(NodeReview),
    #[doc = r" A retained Bitcoin transaction decision."]
    Bitcoin(Box<BitcoinOutcome>),
    #[doc = r" A Liquid archive review."]
    Liquid(LiquidReview),
    #[doc = r" Core Lightning movements that did not all reconcile."]
    #[doc = r" An archived Lightning source record that did not post."]
    ArchivedLightning(ArchivedLightningIssue),
    #[doc = r" A statement event that needs review."]
    StatementReview(StatementReview),
    #[doc = r" A plugin connection's managed-balance activity with accounting unknowns."]
    ManagedBalance(ManagedBalanceReview),
    #[doc = r" Saved event metadata that conflicts with the rebuilt journal's lines."]
    MetadataReview(MetadataReview),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SharedKindDetail {
    MetadataReview(MetadataReview),
    NodeWallet(NodeReview),
    Liquid(LiquidReview),
    ArchivedLightning(ArchivedLightningIssue),
    Bitcoin(RetainedBitcoinOutcome),
}

#[doc = r" Decodes the typed detail of one retained build issue."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects detail that matches no retained issue shape or fails its owner's validation."]
pub fn decode(issue: &JournalIssue) -> Result<IssueDetail, ProjectionError> {
    match issue.kind.as_str() {
        STATEMENT_REVIEW_KIND => {
            from_bytes(issue).map(|reason| IssueDetail::StatementReview(StatementReview { reason }))
        }
        MANAGED_BALANCE_REVIEW_KIND => from_bytes(issue).map(IssueDetail::ManagedBalance),
        _ => shared_kind(issue),
    }
}

fn shared_kind(issue: &JournalIssue) -> Result<IssueDetail, ProjectionError> {
    match from_bytes(issue)? {
        SharedKindDetail::MetadataReview(detail) => Ok(IssueDetail::MetadataReview(detail)),
        SharedKindDetail::NodeWallet(detail) => Ok(IssueDetail::NodeWallet(detail)),
        SharedKindDetail::Liquid(detail) => Ok(IssueDetail::Liquid(detail)),
        SharedKindDetail::ArchivedLightning(detail) => Ok(IssueDetail::ArchivedLightning(detail)),
        SharedKindDetail::Bitcoin(detail) => bitcoin(&detail),
    }
}

fn bitcoin(outcome: &RetainedBitcoinOutcome) -> Result<IssueDetail, ProjectionError> {
    outcome.validate()?;
    Ok(IssueDetail::Bitcoin(Box::new(outcome.display()?)))
}

fn from_bytes<T: for<'de> Deserialize<'de>>(issue: &JournalIssue) -> Result<T, ProjectionError> {
    serde_json::from_slice(&issue.bytes).map_err(|source| ProjectionError::InvalidRequestCause {
        reason: "journal issue detail matches no retained issue shape",
        source: Box::new(DecodeCause::new(source)),
    })
}

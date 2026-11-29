#![doc = r" Typed detail encodings of retained journal build issues."]

mod archived;
mod bitcoin;
mod bitcoin_reason;
mod decode_cause;
mod decoded;
mod liquid;
mod managed_balance;
mod node_wallet;
mod statement;

pub use super::archived_model::ArchivedSourceIssueAuthority;
pub use archived::{ArchivedIssueAuthority, ArchivedLightningIssue};
pub(in crate::projection) use bitcoin::RetainedBitcoinOutcome;
pub(in crate::projection) use bitcoin::origin_key;
pub use bitcoin::{BitcoinOutcome, journal_origin};
pub(crate) use bitcoin_reason::{
    ConclusionReason, LifecycleRoutingReview, NodeWalletReviews, RoutingReview,
};
pub use bitcoin_reason::{OutcomeReason, ReasonCode, SpendIssue};
pub(crate) use clams_core::bitcoin::processing::BitcoinGroupReview as GroupReview;
pub use decode_cause::DecodeCause;
pub use decoded::{IssueDetail, MetadataReview, StatementReview, decode};
pub use liquid::LiquidReview;
pub use managed_balance::ManagedBalanceReview;
pub use node_wallet::NodeReview;
pub use statement::statement_review_reason;

#[doc = r" Issue kind of a statement event that needs review; its detail is the reason text."]
pub const STATEMENT_REVIEW_KIND: &str = "statement-review";

#[doc = r" Issue kind of a managed-balance activity with accounting unknowns."]
pub const MANAGED_BALANCE_REVIEW_KIND: &str = "managed_balance_review";

#[doc = r" Encodes issue detail as sorted-key JSON, the retained issue-detail encoding."]
pub(in crate::projection) fn encode(
    detail: &impl serde::Serialize,
) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(&serde_json::to_value(detail)?)
}

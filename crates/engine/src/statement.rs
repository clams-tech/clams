#![doc = r" Source-neutral statement import outcomes and retained evidence reads."]
pub(crate) mod chain_row;
mod delete;
pub(crate) mod import;
mod original;
mod preview;
pub use preview::{PreviewEvent, StatementPreview, StatementPreviewRow};
mod reads;
mod support;
pub(crate) use original::Original;
pub use support::BoundedEncodeError;
pub(crate) use support::{
    CorrectionError, MAX_POLICY_BYTES, encode_bounded, next_revision, pending_corrections,
    require_all_applied,
};

use clams_ledger::Revision;
use serde::{Deserialize, Serialize};

#[doc = r" Explicit authority to replace a previously retained source event."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementEventCorrection {
    #[doc = r" Wallet-qualified statement event identity returned by import."]
    pub event_id: String,
    #[doc = r" Exact prior source revision reviewed by the caller."]
    pub expected_revision: Revision,
}

impl StatementEventCorrection {
    #[doc = r" Authorizes replacement of `event_id` when its stored revision equals `expected_revision`."]
    #[must_use]
    pub fn new(event_id: impl Into<String>, expected_revision: Revision) -> Self {
        Self {
            event_id: event_id.into(),
            expected_revision,
        }
    }
}

#[doc = r" The committed import: the content-keyed file, its distinct events and any needed review."]
#[non_exhaustive]
#[derive(Debug)]
pub struct StatementImportReceipt {
    #[doc = r" Content identity of the stored file: lowercase hex SHA-256."]
    pub archive_id: String,
    #[doc = r" Root revision of the single import commit, or of the earlier import when unchanged."]
    pub revision: Revision,
    #[doc = r" False when the identical file was already imported and nothing was written."]
    pub imported: bool,
    #[doc = r" Distinct wallet-qualified event identities, in sorted identity order."]
    pub event_ids: Vec<String>,
    #[doc = r" Number of distinct committed outcomes requiring review, including conflicts."]
    pub review_rows: usize,
    #[doc = r" Per-event correction authority and outcome facts in requested-event order."]
    pub outcomes: Vec<StatementImportOutcome>,
}

#[doc = r" Durable per-event facts needed to inspect an import and authorize correction."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatementImportOutcome {
    #[doc = r" Event identity requested by this application, including for a conflict."]
    pub requested_event_id: String,
    #[doc = r" Current revision of the requested base event at receipt construction."]
    pub current_target_revision: Revision,
    #[doc = r" Current disposition of the requested base event at receipt construction."]
    pub current_target_disposition: StatementEventDisposition,
    #[doc = r" Actual event identity emitted by the application audit."]
    #[doc = r""]
    #[doc = r" An unauthorized change emits a separate conflict review identity while"]
    #[doc = r" `requested_event_id` continues to name the base target for correction."]
    pub outcome_event_id: String,
    #[doc = r" Current revision of `outcome_event_id` at receipt construction."]
    pub current_outcome_revision: Revision,
    #[doc = r" Whether the immutable application audit classified this outcome as review."]
    pub outcome_review_at_application: bool,
    #[doc = r" Current disposition of `outcome_event_id` at receipt construction."]
    pub current_outcome_disposition: StatementEventDisposition,
}

#[doc = r" Public summary of a retained statement event disposition."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatementEventDisposition {
    #[doc = r" A validated managed or ordinary Lightning transfer endpoint."]
    Endpoint,
    #[doc = r" A validated managed exchange transaction."]
    Trade,
    #[doc = r" A validated single-asset managed cash movement or adjustment."]
    Movement,
    #[doc = "A confirmed Bitcoin transaction retained by the native chain archive."]
    Onchain,
    #[doc = "A confirmed transaction retained by the native Liquid chain archive."]
    LiquidChain,
    #[doc = r" An outcome requiring explicit review."]
    Review,
    #[doc = r" Source facts explicitly recorded as unavailable."]
    Unavailable,
}

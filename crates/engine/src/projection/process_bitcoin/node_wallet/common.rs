#![doc = "Shared helpers for node-wallet Bitcoin processing: closes, resolution and support."]

mod closes;
mod resolution;
mod support;

pub(super) use closes::channel_close_purpose;
pub(super) use resolution::{
    confirmation_time, resolve_group, resolve_node_reported_group, resolve_wallet_transaction,
};
pub(super) use support::{
    channel_row, channel_supports, decode_channel, decode_lnd_transaction, evidence_ref,
    has_wallet_transaction_binding, other_wallet_owns, transaction_support,
};

use crate::ProjectionError;
use crate::projection::issue_detail::NodeReview;
use bitcoin::Network;

use super::super::{LndSource, Source};
use super::NodeWalletOutcome;

#[doc = r" The configured LND run of `source`, or `None` when it is not an LND node."]
pub(super) fn configured_lnd(source: &Source) -> Option<&LndSource> {
    (source.kind == clams_storage_sqlite::api::ConnectionKind::Lnd)
        .then_some(source.lnd.as_ref())
        .flatten()
}

pub(super) fn review_outcome(
    kind: &'static str,
    code: &'static str,
    detail: impl serde::Serialize,
) -> Result<NodeWalletOutcome, ProjectionError> {
    let review = NodeReview {
        code: code.to_owned(),
        detail: serde_json::to_string(&detail)?,
    };
    Ok(NodeWalletOutcome {
        kind,
        disposition: "needs_review",
        journal_ids: Vec::new(),
        journals: Vec::new(),
        review: true,
        related_details: vec![review],
    })
}

pub(super) fn network(source: &Source) -> Result<Network, String> {
    source
        .scope
        .network
        .parse()
        .map_err(|error| format!("LND archive network is invalid: {error}"))
}

pub(super) const fn skipped(kind: &'static str) -> NodeWalletOutcome {
    NodeWalletOutcome {
        kind,
        disposition: "skipped",
        journal_ids: Vec::new(),
        journals: Vec::new(),
        review: false,
        related_details: Vec::new(),
    }
}

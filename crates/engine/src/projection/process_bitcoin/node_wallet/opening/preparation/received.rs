#![doc = r" Pushes a peer made to this node when it opened a channel."]

use crate::projection::process_bitcoin::node_wallet::review_text;
use std::collections::BTreeMap;

use bitcoin::OutPoint;
use clams_core::node_wallet_funding::{
    NodeWalletFundingDisposition, NodeWalletReceivedPushInput, prepare_node_wallet_received_push,
};
use clams_ledger::{DateTime, Utc};

use crate::ProjectionError;

use super::super::super::{
    NodeWalletOutcome,
    common::{confirmation_time, network, review_outcome},
};
use super::super::helpers::ChannelCandidate;
use super::planning::PreparedChannels;
use super::posting::{post_channels, skipped_outcome};
use super::{OpeningRequest, Reviewed, selection::CandidateAssessment};

#[doc = r" Journals each received push at the peer funding transaction's chain"]
#[doc = r" confirmation time. The user's on-chain source supplies that confirmation; until"]
#[doc = r" it hydrates, the opening stays in review. The peer's inputs are never needed."]
pub(super) fn prepare_received<'a>(
    request: &OpeningRequest<'a>,
    candidates: &BTreeMap<OutPoint, ChannelCandidate<'a>>,
    assessment: &CandidateAssessment,
) -> Result<NodeWalletOutcome, ProjectionError> {
    let Some(first) = assessment
        .received_pushes
        .first()
        .and_then(|outpoint| candidates.get(outpoint))
    else {
        return Err(ProjectionError::InvalidRequest(
            "selected LND received push disappeared during preparation",
        ));
    };
    let received_at = match confirmation_time(request.group, request.txid_text) {
        Ok(received_at) => received_at,
        Err(reason) => {
            return review_outcome(
                "funding",
                "received_push_confirmation_unavailable",
                serde_json::json!({"source": first.support.evidence, "reason": reason}),
            );
        }
    };
    let mut prepared = PreparedChannels { plans: Vec::new() };
    for outpoint in &assessment.received_pushes {
        let Some(candidate) = candidates.get(outpoint) else {
            return Err(ProjectionError::InvalidRequest(
                "selected LND received push disappeared during preparation",
            ));
        };
        if let Err(outcome) = prepare_one(request, candidate, received_at, &mut prepared)? {
            return Ok(outcome);
        }
    }
    if prepared.plans.is_empty() {
        Ok(skipped_outcome())
    } else {
        post_channels(request, &prepared)
    }
}

fn prepare_one(
    request: &OpeningRequest<'_>,
    candidate: &ChannelCandidate<'_>,
    received_at: DateTime<Utc>,
    prepared: &mut PreparedChannels,
) -> Result<Reviewed<()>, ProjectionError> {
    let result = prepare_node_wallet_received_push(
        NodeWalletReceivedPushInput {
            network: network(request.source).map_err(ProjectionError::invalid_because(
                "LND archive network is invalid",
            ))?,
            node_connection: request.source.connection_id,
            native_record: &candidate.record,
            received_at,
            open_movement_msats: None,
        },
        request.asset,
    )
    .map_err(ProjectionError::invalid_because(
        "LND received push preparation failed",
    ))?;
    match result.disposition {
        NodeWalletFundingDisposition::Planned(plans) => {
            prepared.plans.extend(plans);
            Ok(Ok(()))
        }
        NodeWalletFundingDisposition::Skipped(_) => Ok(Ok(())),
        NodeWalletFundingDisposition::NeedsReview(reason) => Ok(Err(review_outcome(
            "funding",
            "node_wallet_funding_review",
            serde_json::json!({
                "source": candidate.support.evidence,
                "reason": review_text::review_reason_text(&reason)?,
            }),
        )?)),
    }
}

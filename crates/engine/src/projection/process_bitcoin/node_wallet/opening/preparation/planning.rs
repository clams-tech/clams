#![doc = "Plans the channels of a node-wallet opening."]

use crate::projection::process_bitcoin::node_wallet::review_text;
use std::collections::BTreeMap;

use bitcoin::OutPoint;
use clams_core::node_wallet_funding::{
    NodeWalletFundingDisposition, NodeWalletFundingInput, NodeWalletPeer,
    prepare_node_wallet_funding_group,
};
use clams_journal::JournalPlan;

use crate::ProjectionError;

use super::super::super::{
    NodeWalletOutcome,
    common::{network, review_outcome},
};
use super::super::helpers::ChannelCandidate;
use super::posting::{post_channels, skipped_outcome};
use super::{OpeningRequest, evidence::OpeningEvidence};

pub(super) struct PreparedChannels {
    pub(super) plans: Vec<JournalPlan>,
}

pub(super) fn prepare_channels(
    request: &OpeningRequest<'_>,
    candidates: &BTreeMap<OutPoint, ChannelCandidate<'_>>,
    evidence: OpeningEvidence,
) -> Result<NodeWalletOutcome, ProjectionError> {
    let mut channels = candidates.values();
    let Some(candidate) = channels.next() else {
        return Ok(skipped_outcome());
    };
    let siblings = channels
        .map(|channel| {
            (
                &channel.record,
                owned_peer(request, channel.record.outpoint()),
                None,
            )
        })
        .collect::<Vec<_>>();
    let result = prepare_node_wallet_funding_group(
        NodeWalletFundingInput {
            network: network(request.source).map_err(ProjectionError::invalid_because(
                "LND archive network is invalid",
            ))?,
            node_connection: request.source.connection_id,
            native_record: &candidate.record,
            local_onchain_wallet: request.source.connection_id,
            peer: owned_peer(request, candidate.record.outpoint()),
            transaction: evidence.transaction,
            confirmation: evidence.confirmation,
            open_movement_msats: None,
        },
        &siblings,
        request.asset,
    );
    match result {
        Ok(result) => match result.disposition {
            NodeWalletFundingDisposition::Planned(plans) => {
                post_channels(request, &PreparedChannels { plans })
            }
            NodeWalletFundingDisposition::Skipped(_) => Ok(skipped_outcome()),
            NodeWalletFundingDisposition::NeedsReview(reason) => review_outcome(
                "funding",
                "node_wallet_funding_review",
                serde_json::json!({
                    "source": candidate.support.evidence,
                    "reason": review_text::review_reason_text(&reason)?,
                }),
            ),
        },
        Err(error) => review_outcome(
            "funding",
            "funding_preparation_failed",
            serde_json::json!({"source": candidate.support.evidence, "error": error.to_string()}),
        ),
    }
}

#[doc = r" The channel's peer: another owned node when one reports the same channel, whose"]
#[doc = r" side, and any push to it, this funder books."]
fn owned_peer(request: &OpeningRequest<'_>, outpoint: OutPoint) -> NodeWalletPeer {
    request
        .nodes
        .peer(outpoint, request.source.connection_id)
        .map_or(NodeWalletPeer::External, |peer| NodeWalletPeer::Owned {
            lightning_wallet: peer,
            onchain_wallet: peer,
        })
}

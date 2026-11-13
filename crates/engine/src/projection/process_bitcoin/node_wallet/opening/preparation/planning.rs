#![doc = "Plans the channels of a node-wallet opening."]

use crate::projection::process_bitcoin::node_wallet::review_text;
use std::collections::BTreeMap;

use bitcoin::OutPoint;
use clams_core::node_wallet_funding::{
    NodeWalletFundingDisposition, NodeWalletFundingInput, NodeWalletPeer,
    prepare_node_wallet_funding,
};
use clams_journal::JournalPlan;

use crate::ProjectionError;

use super::super::super::common::{network, review_outcome};
use super::super::helpers::ChannelCandidate;
use super::{OpeningRequest, Reviewed, evidence::OpeningEvidence, selection::CandidateAssessment};

pub(super) struct PreparedChannels {
    pub(super) plans: Vec<JournalPlan>,
}

pub(super) fn prepare_channels(
    request: &OpeningRequest<'_>,
    candidates: &BTreeMap<OutPoint, ChannelCandidate<'_>>,
    assessment: CandidateAssessment,
    evidence: &OpeningEvidence,
) -> Result<Reviewed<PreparedChannels>, ProjectionError> {
    let mut prepared = PreparedChannels { plans: Vec::new() };
    for outpoint in assessment.local_outpoints {
        let Some(candidate) = candidates.get(&outpoint) else {
            return Err(ProjectionError::InvalidRequest(
                "selected LND funding outpoint disappeared during preparation",
            ));
        };
        match prepare_one_channel(request, candidate, evidence)? {
            Ok(plans) => prepared.plans.extend(plans),
            Err(outcome) => return Ok(Err(outcome)),
        }
    }
    Ok(Ok(prepared))
}

fn prepare_one_channel(
    request: &OpeningRequest<'_>,
    candidate: &ChannelCandidate<'_>,
    evidence: &OpeningEvidence,
) -> Result<Reviewed<Vec<JournalPlan>>, ProjectionError> {
    let result = match prepare_node_wallet_funding(
        NodeWalletFundingInput {
            network: network(request.source).map_err(ProjectionError::invalid_because(
                "LND archive network is invalid",
            ))?,
            node_connection: request.source.connection_id,
            native_record: &candidate.record,
            local_onchain_wallet: request.source.connection_id,
            peer: owned_peer(request, candidate.record.outpoint()),
            transaction: evidence.transaction.clone(),
            confirmation: evidence.confirmation,
            open_movement_msats: None,
        },
        request.asset,
    ) {
        Ok(value) => value,
        Err(error) => {
            return Ok(Err(review_outcome(
                "funding",
                "funding_preparation_failed",
                serde_json::json!({"source": candidate.support.evidence, "error": error.to_string()}),
            )?));
        }
    };
    outcome_plan(result, candidate)
}

#[doc = r" The channel's peer: another owned node when one reports the same channel, whose"]
#[doc = r" side, and any push to it, this funder books."]
pub(super) fn owned_peer(request: &OpeningRequest<'_>, outpoint: OutPoint) -> NodeWalletPeer {
    request
        .nodes
        .peer(outpoint, request.source.connection_id)
        .map_or(NodeWalletPeer::External, |peer| NodeWalletPeer::Owned {
            lightning_wallet: peer,
            onchain_wallet: peer,
        })
}

fn outcome_plan(
    result: clams_core::node_wallet_funding::NodeWalletFundingResult,
    candidate: &ChannelCandidate<'_>,
) -> Result<Reviewed<Vec<JournalPlan>>, ProjectionError> {
    match result.disposition {
        NodeWalletFundingDisposition::Planned(plans) => Ok(Ok(plans)),
        NodeWalletFundingDisposition::Skipped(_) => Ok(Ok(Vec::new())),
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

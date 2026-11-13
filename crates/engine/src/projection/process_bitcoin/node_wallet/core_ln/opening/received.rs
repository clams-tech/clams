#![doc = r" Pushes a peer made to this node when it opened a channel."]

use clams_core::node_wallet_funding::{
    NodeWalletFundingDisposition, NodeWalletReceivedPushInput, prepare_node_wallet_received_push,
};

use crate::ProjectionError;

use super::super::super::common::network;
use super::super::super::review_text;
use super::super::facts::{NodeFacts, Opening};
use super::super::{CoreLnRequest, Decided};
use super::{open_movement, opening_decision};

#[doc = r" The peer openings, current or forgotten, that pushed a positive amount to this node."]
#[doc = r" A push from an owned peer is that funder's to book."]
pub(super) fn received_pushes<'a>(
    request: &CoreLnRequest<'_>,
    facts: &'a NodeFacts,
) -> Vec<&'a Opening> {
    facts
        .openings
        .iter()
        .filter(|opening| opening.record.pushed_by_peer())
        .filter(|opening| {
            request
                .nodes
                .peer(opening.record.outpoint(), request.source.connection_id)
                .is_none()
        })
        .collect()
}

#[doc = r" Journals each received push at the time of the node's channel-open movement."]
#[doc = r" The peer's funding transaction is never needed: its inputs are the peer's. Without"]
#[doc = r" the movement the opening stays in review."]
pub(super) fn prepare(
    request: &CoreLnRequest<'_>,
    facts: &NodeFacts,
    received: &[&Opening],
) -> Result<Decided, ProjectionError> {
    let network = network(request.source).map_err(ProjectionError::invalid_because(
        "CoreLn archive network is invalid",
    ))?;
    let mut plans = Vec::new();
    for opening in received {
        let Some((received_at, open_msats)) =
            open_movement(facts, opening.record.outpoint(), request.txid)?
        else {
            return Ok(Decided::Review(
                "opening_movement_missing",
                serde_json::json!({"source": opening.evidence, "reason": "the node reported no channel_open movement"}),
            ));
        };
        let result = prepare_node_wallet_received_push(
            NodeWalletReceivedPushInput {
                network,
                node_connection: request.source.connection_id,
                native_record: &opening.record,
                received_at,
                open_movement_msats: opening.closed.then_some(open_msats),
            },
            request.asset,
        )
        .map_err(ProjectionError::invalid_because(
            "CoreLn received push preparation failed",
        ))?;
        match result.disposition {
            NodeWalletFundingDisposition::Planned(planned) => {
                plans.extend(planned);
            }
            NodeWalletFundingDisposition::Skipped(_) => {}
            NodeWalletFundingDisposition::NeedsReview(reason) => {
                return Ok(Decided::Review(
                    "node_wallet_funding_review",
                    serde_json::json!({
                        "source": opening.evidence,
                        "reason": review_text::review_reason_text(&reason)?,
                    }),
                ));
            }
        }
    }
    Ok(opening_decision(plans))
}

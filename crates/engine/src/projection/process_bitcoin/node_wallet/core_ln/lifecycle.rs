#![doc = "Decides a Core Lightning receipt or close that is not a funding transaction."]

use clams_core::node_wallet_core_ln::{
    CoreLnLifecycle, CoreLnLifecycleFacts, prepare_node_wallet_core_ln,
};

use crate::ProjectionError;

use super::super::common::network;
use super::facts::NodeFacts;
use super::{CoreLnRequest, Decided, Planned};

#[doc = r" Decides a receipt or close that is not a funding transaction."]
pub(super) fn prepare(
    request: &CoreLnRequest<'_>,
    facts: &NodeFacts,
) -> Result<Option<Decided>, ProjectionError> {
    let network = network(request.source).map_err(ProjectionError::invalid_because(
        "CoreLn archive network is invalid",
    ))?;
    let decision = prepare_node_wallet_core_ln(CoreLnLifecycleFacts {
        network,
        node: request.source.connection_id,
        asset: request.asset,
        transaction: &facts.transaction,
        block_height: facts.block_height,
        tip_height: request.source.core_ln_tip,
        wallet_outputs: &facts.wallet_outputs,
        delayed_return: facts.delayed_return,
        chain_moves: &facts.chain_moves,
        channel_fundings: &facts.channel_fundings,
    })
    .map_err(ProjectionError::invalid_because(
        "CoreLn node-wallet decision failed",
    ))?;
    Ok(match decision {
        CoreLnLifecycle::Pending | CoreLnLifecycle::NotApplicable => None,
        CoreLnLifecycle::NotNodeActivity => Some(Decided::Skipped),
        CoreLnLifecycle::Planned { plan, claims } => Some(Decided::Planned(Planned {
            kind: super::super::posting::outcome_kind(plan.activity()),
            plans: vec![plan],
            claims,
        })),
        CoreLnLifecycle::NeedsReview(review) => Some(Decided::Review(
            review.code(),
            serde_json::json!({"source": facts.evidence, "reason": review.code()}),
        )),
    })
}

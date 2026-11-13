#![doc = "Plans every channel opening a Core Lightning node reports in a funding transaction."]

mod received;

use bitcoin::{OutPoint, Txid};
use clams_core::node_wallet_funding::{
    NodeReportedConfirmation, NodeWalletFundingDisposition, NodeWalletFundingInput, NodeWalletPeer,
    prepare_node_wallet_funding,
};
use clams_journal::{JournalPlan, bitcoin::ResolvedBitcoinTransaction};
use clams_ledger::{DateTime, Utc};
use clams_source::funding::FundingOpener;

use crate::ProjectionError;

use super::super::common::{network, resolve_node_reported_group};
use super::super::review_text;
use super::facts::{NodeFacts, Opening};
use super::{CoreLnRequest, Decided, Planned};

#[doc = r" Plans every opening the node reports in this funding transaction."]
#[doc = r" Remote openings without owned value or a push are skipped; a push a peer"]
#[doc = r" made to this node posts at the node's channel-open movement time. An"]
#[doc = r" unconfirmed funding transaction keeps its ordinary preparation."]
pub(super) fn prepare(
    request: &CoreLnRequest<'_>,
    facts: &NodeFacts,
) -> Result<Option<Decided>, ProjectionError> {
    facts
        .block_height
        .filter(|height| *height > 0)
        .map(|height| prepare_confirmed(request, facts, height))
        .transpose()
}

fn prepare_confirmed(
    request: &CoreLnRequest<'_>,
    facts: &NodeFacts,
    height: u32,
) -> Result<Decided, ProjectionError> {
    let received = received::received_pushes(request, facts);
    match (involves_node(facts), received.is_empty()) {
        (false, true) => {
            return Ok(Decided::Skipped);
        }
        (false, false) => return received::prepare(request, facts, &received),
        (true, false) => {
            return Ok(Decided::Review(
                "received_push_with_node_funding",
                serde_json::json!({
                    "source": facts.evidence,
                    "reason": "a peer opening that pushed to this node shares a transaction this node funds",
                }),
            ));
        }
        (true, true) => {}
    }
    let Some(count) = inclusion_count(request, height) else {
        return Ok(Decided::Review(
            "inclusion_unavailable",
            serde_json::json!({"reason": "the reported height is above the node's reported tip"}),
        ));
    };
    let transaction =
        match resolve_node_reported_group(request.group, request.txid_text, request.options) {
            Ok(value) => value,
            Err(reason) => {
                return Ok(Decided::Review(
                    "transaction_evidence_review",
                    serde_json::json!({"reason": reason, "source": facts.evidence}),
                ));
            }
        };
    let mut plans = Vec::new();
    for opening in &facts.openings {
        let evidence = &opening.evidence;
        let Some((timestamp, open_msats)) =
            open_movement(facts, opening.record.outpoint(), request.txid)?
        else {
            return Ok(Decided::Review(
                "opening_movement_missing",
                serde_json::json!({"source": evidence, "reason": "the node reported no channel_open movement"}),
            ));
        };
        let confirmation = NodeReportedConfirmation {
            source_connection: request.source.connection_id,
            confirmation_count: count,
            block_height: height,
            block_hash: None,
            transaction_timestamp: timestamp,
        };
        let result = match plan_one(
            request,
            opening,
            open_msats,
            transaction.clone(),
            confirmation,
        ) {
            Ok(result) => result,
            Err(error) => {
                return Ok(Decided::Review(
                    "funding_preparation_failed",
                    serde_json::json!({"source": evidence, "error": error.to_string()}),
                ));
            }
        };
        match result.disposition {
            NodeWalletFundingDisposition::Planned(planned) => {
                plans.extend(planned);
            }
            NodeWalletFundingDisposition::Skipped(_) => {}
            NodeWalletFundingDisposition::NeedsReview(reason) => {
                return Ok(Decided::Review(
                    "node_wallet_funding_review",
                    serde_json::json!({
                        "source": evidence,
                        "reason": review_text::review_reason_text(&reason)?,
                    }),
                ));
            }
        }
    }
    Ok(opening_decision(plans))
}

#[doc = r" Confirmations of a transaction at `height` under the node's reported tip."]
fn inclusion_count(request: &CoreLnRequest<'_>, height: u32) -> Option<u32> {
    request
        .source
        .core_ln_tip
        .and_then(|tip| tip.checked_sub(height))
        .and_then(|depth| depth.checked_add(1))
}

#[doc = r" Whether the node opened a channel here or its wallet funds or receives value."]
fn involves_node(facts: &NodeFacts) -> bool {
    let txid = facts.transaction.compute_txid();
    facts
        .openings
        .iter()
        .any(|opening| opening.record.opener() != Some(FundingOpener::Remote))
        || facts
            .transaction
            .input
            .iter()
            .any(|input| facts.wallet_outputs.contains(&input.previous_output))
        || (0_u32..)
            .zip(&facts.transaction.output)
            .any(|(vout, _)| facts.wallet_outputs.contains(&OutPoint::new(txid, vout)))
}

#[doc = r" A forgotten channel's closed record omits its contributions, so its opening"]
#[doc = r" rests on the node's channel-open movement; its push is the closed record's."]
fn plan_one(
    request: &CoreLnRequest<'_>,
    opening: &Opening,
    open_msats: u64,
    transaction: ResolvedBitcoinTransaction,
    confirmation: NodeReportedConfirmation,
) -> Result<
    clams_core::node_wallet_funding::NodeWalletFundingResult,
    Box<dyn std::error::Error + Send + Sync>,
> {
    let network = network(request.source)?;
    Ok(prepare_node_wallet_funding(
        NodeWalletFundingInput {
            network,
            node_connection: request.source.connection_id,
            native_record: &opening.record,
            local_onchain_wallet: request.source.connection_id,
            peer: owned_peer(request, opening),
            transaction,
            confirmation,
            open_movement_msats: opening.closed.then_some(open_msats),
        },
        request.asset,
    )?)
}

#[doc = r" The peer of a channel this node opened: another owned node when one reports the"]
#[doc = r" same channel, whose side, and any push to it, this funder books."]
fn owned_peer(request: &CoreLnRequest<'_>, opening: &Opening) -> NodeWalletPeer {
    if opening.record.opener() != Some(FundingOpener::Local) {
        return NodeWalletPeer::External;
    }
    request
        .nodes
        .peer(opening.record.outpoint(), request.source.connection_id)
        .map_or(NodeWalletPeer::External, |peer| NodeWalletPeer::Owned {
            lightning_wallet: peer,
            onchain_wallet: peer,
        })
}

fn opening_decision(plans: Vec<JournalPlan>) -> Decided {
    if plans.is_empty() {
        return Decided::Skipped;
    }
    Decided::Planned(Planned {
        kind: "funding",
        plans,
        claims: clams_core::node_wallet_claims::NodeWalletClaims::default(),
    })
}

#[doc = r" Time and local credit of the node's channel-open movement."]
fn open_movement(
    facts: &NodeFacts,
    funding: OutPoint,
    txid: Txid,
) -> Result<Option<(DateTime<Utc>, u64)>, ProjectionError> {
    let Some(record) = facts.chain_moves.iter().find(|record| {
        record.primary_tag() == "channel_open"
            && record
                .chain()
                .is_some_and(|chain| chain.utxo() == funding && funding.txid == txid)
    }) else {
        return Ok(None);
    };
    let seconds = i64::try_from(record.timestamp()).map_err(ProjectionError::invalid_because(
        "CoreLn movement timestamp exceeds i64",
    ))?;
    Ok(DateTime::<Utc>::from_timestamp(seconds, 0)
        .filter(|time| time.timestamp() > 0)
        .map(|time| (time, record.credit_msat())))
}

#![doc = "Plans every channel opening a Core Lightning node reports in a funding transaction."]

mod received;

use bitcoin::{OutPoint, Txid};
use clams_core::node_wallet_funding::{
    NodeReportedConfirmation, NodeWalletFundingDisposition, NodeWalletFundingInput, NodeWalletPeer,
    prepare_node_wallet_funding_group,
};
use clams_journal::JournalPlan;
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
    let mut members = Vec::new();
    let mut earliest = None;
    for opening in &facts.openings {
        let Some((timestamp, amount)) =
            open_movement(facts, opening.record.outpoint(), request.txid)?
        else {
            return Ok(Decided::Review(
                "opening_movement_missing",
                serde_json::json!({"source": opening.evidence}),
            ));
        };
        earliest = Some(
            earliest.map_or(timestamp, |previous: clams_ledger::Timestamp| {
                previous.min(timestamp)
            }),
        );
        members.push((
            &opening.record,
            owned_peer(request, opening),
            opening.closed.then_some(amount),
        ));
    }
    let (
        Some((&(native_record, peer, open_movement_msats), siblings)),
        Some(transaction_timestamp),
    ) = (members.split_first(), earliest)
    else {
        return Ok(Decided::Skipped);
    };
    let confirmation = NodeReportedConfirmation {
        source_connection: request.source.connection_id,
        confirmation_count: count,
        block_height: height,
        block_hash: None,
        transaction_timestamp,
    };
    let network = network(request.source).map_err(ProjectionError::invalid_because(
        "invalid Core Lightning network",
    ))?;
    let result = prepare_node_wallet_funding_group(
        NodeWalletFundingInput {
            network,
            node_connection: request.source.connection_id,
            native_record,
            local_onchain_wallet: request.source.connection_id,
            peer,
            transaction,
            confirmation,
            open_movement_msats,
        },
        siblings,
        request.asset,
    );
    Ok(match result {
        Ok(result) => match result.disposition {
            NodeWalletFundingDisposition::Planned(plans) => opening_decision(plans),
            NodeWalletFundingDisposition::Skipped(_) => Decided::Skipped,
            NodeWalletFundingDisposition::NeedsReview(reason) => Decided::Review(
                "node_wallet_funding_review",
                serde_json::json!({"source": facts.evidence, "reason": review_text::review_reason_text(&reason)?}),
            ),
        },
        Err(error) => Decided::Review(
            "funding_preparation_failed",
            serde_json::json!({"source":facts.evidence,"error":error.to_string()}),
        ),
    })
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
) -> Result<Option<(clams_ledger::Timestamp, u64)>, ProjectionError> {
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
    Ok(clams_ledger::Timestamp::from_timestamp(seconds, 0)
        .filter(|time| time.timestamp() > 0)
        .map(|time| (time, record.credit_msat())))
}

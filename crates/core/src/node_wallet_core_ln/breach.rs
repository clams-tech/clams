#![doc = "Classification of Core Lightning breach closes from node records."]
use bitcoin::{OutPoint, Txid};
use clams_journal::channel::NodeWalletBreach;
use clams_source::movements::{MovementAccount, NativeMovementRecord};

use super::prepare::created_by;
use super::types::{CoreLnLifecycleFacts, CoreLnReview};
use super::value::whole_sats;

type Reviewed<T> = Result<T, CoreLnReview>;

#[doc = r" Tags on outputs of a peer's revoked commitment this side took or holds."]
const PEER_REVOKED_TAGS: [&str; 3] = ["deposit", "penalty", "anchor"];

#[doc = r" Tags on outputs of this side's revoked commitment."]
const LOCAL_REVOKED_TAGS: [&str; 4] = ["deposit", "penalized", "anchor", "to_them"];

#[doc = r" The breach a close's chain moves report, if any. A channel-account"]
#[doc = r" `penalty` credit on a closing output means the peer published a revoked"]
#[doc = r" commitment and this side's justice spend took that output. An external"]
#[doc = r" `penalized` deposit means the peer's penalty took an output of this side's"]
#[doc = r" revoked commitment. Stolen or burned outputs, mixed reports, and any output"]
#[doc = r" the report does not account for stay in review."]
pub(super) fn classify(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    close: &NativeMovementRecord,
    moves: &[&NativeMovementRecord],
) -> Option<Reviewed<NodeWalletBreach>> {
    let created = moves
        .iter()
        .copied()
        .filter(|record| created_by(record, txid))
        .collect::<Vec<_>>();
    let has = |tag: &str| created.iter().any(|record| record.primary_tag() == tag);
    let justice = has("penalty");
    let taken = created
        .iter()
        .copied()
        .filter(|record| record.primary_tag() == "penalized")
        .collect::<Vec<_>>();
    let unsupported = ["stolen", "to_miner"].into_iter().any(has)
        || created
            .iter()
            .any(|record| record.primary_tag() == "penalty" && record.account() != close.account())
        || (justice && !taken.is_empty());
    if unsupported {
        return Some(Err(CoreLnReview::PenaltyUnsupported));
    }
    if justice {
        return Some(
            explained(facts, txid, &created, &PEER_REVOKED_TAGS)
                .map(|()| NodeWalletBreach::PeerRevoked),
        );
    }
    if taken.is_empty() {
        return None;
    }
    if let Err(review) = explained(facts, txid, &created, &LOCAL_REVOKED_TAGS) {
        return Some(Err(review));
    }
    let outputs = taken
        .into_iter()
        .filter(|record| record.account() == &MovementAccount::External)
        .filter_map(|record| {
            let chain = record.chain()?;
            Some((chain.utxo(), whole_sats(record.credit_msat())?))
        })
        .collect();
    Some(Ok(NodeWalletBreach::LocalRevoked { taken: outputs }))
}

#[doc = r" Every output of the revoked commitment has a chain move with an expected tag."]
fn explained(
    facts: CoreLnLifecycleFacts<'_>,
    txid: Txid,
    created: &[&NativeMovementRecord],
    tags: &[&str],
) -> Reviewed<()> {
    (0_u32..)
        .zip(&facts.transaction.output)
        .map(|(vout, _)| vout)
        .find(|vout| {
            !created.iter().any(|record| {
                record
                    .chain()
                    .is_some_and(|chain| chain.utxo() == OutPoint::new(txid, *vout))
                    && tags.contains(&record.primary_tag())
            })
        })
        .map_or(Ok(()), |vout| {
            Err(CoreLnReview::BreachOutputUnresolved { vout })
        })
}

#![doc = "Meaning of each LND closed-channel resolution for this side's close balance, and which resolutions continue to a second stage."]
use bitcoin::Txid;
use clams_source::routing::{NativeResolutionOutcome as Outcome, NativeResolutionType as Kind};

use super::types::{LndClosedChannel, LndResolution};

#[doc = r" What one reported resolution means for this side's close balance."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Disposition {
    #[doc = r" Owned value a later sweep claims."]
    Claim,
    #[doc = r" Owned HTLC value a second-stage transaction claims into a CSV-delayed"]
    #[doc = r" continuation output."]
    SecondStage,
    #[doc = r" Value the peer took or may still take back, including an incoming HTLC that"]
    #[doc = r" expired unclaimed (BOLT 2 debits it from the peer, BOLT 3 and 5 let only the"]
    #[doc = r" offerer reclaim it after timeout); never part of this side's balance."]
    Peer,
    #[doc = r" This side's anchor, which LND swept: a claim its spend consumes."]
    AnchorClaim,
    #[doc = r" An anchor LND left unclaimed or abandoned, written off in the opener's"]
    #[doc = r" close cost."]
    Anchor,
    #[doc = r" An outgoing HTLC LND abandoned or left unclaimed: neither side is shown"]
    #[doc = r" to have taken it, so it stays in review."]
    HtlcUnresolved,
    #[doc = r" A commitment output LND abandoned, or left unclaimed without naming a"]
    #[doc = r" sweep: whether this side still owns it is unproven."]
    CommitUnresolved,
    #[doc = r" An outcome Clams has no evidence for yet."]
    Unsupported,
}

#[doc = r" Classifies one resolution under BOLT 5. Live LND (regtest, local force closes whose"]
#[doc = r" sweeps confirmed) reports `UNCLAIMED` with a `sweep_txid` on this side's own swept"]
#[doc = r" `to_local`, and `CLAIMED` on a remote force close, so a commitment claim needs a"]
#[doc = r" `sweep_txid` and the wallet spend that proves it, whichever outcome is named. This side claims an outgoing HTLC by timeout and an incoming HTLC"]
#[doc = r" with its preimage. An outgoing HTLC that ends `CLAIMED` was taken by the peer"]
#[doc = r" with the preimage, and an incoming HTLC that timed out was never received;"]
#[doc = r" the payment and invoice journals own that principal, so neither is this"]
#[doc = r" side's balance; an incoming HTLC that ends `ABANDONED` expired unclaimed, and only the"]
#[doc = r" peer can take it back from this side's commitment. `FIRST_STAGE` names the HTLC-timeout or HTLC-success"]
#[doc = r" transaction that spent an HTLC output of this side's own commitment."]
pub(super) const fn disposition(resolution: &LndResolution) -> Disposition {
    let swept = resolution.sweep_txid.is_some();
    match (resolution.kind, resolution.outcome) {
        (Kind::Anchor, Outcome::Claimed) => Disposition::AnchorClaim,
        (Kind::Anchor, _) => Disposition::Anchor,
        (Kind::Commit | Kind::IncomingHtlc, Outcome::Claimed)
        | (Kind::OutgoingHtlc, Outcome::Timeout) => Disposition::Claim,
        (Kind::IncomingHtlc | Kind::OutgoingHtlc, Outcome::FirstStage) => Disposition::SecondStage,
        (Kind::Commit, Outcome::Unclaimed) if swept => Disposition::Claim,
        (Kind::Commit, Outcome::Unclaimed | Outcome::Abandoned) => Disposition::CommitUnresolved,
        (Kind::OutgoingHtlc, Outcome::Abandoned | Outcome::Unclaimed) => {
            Disposition::HtlcUnresolved
        }
        (Kind::OutgoingHtlc, Outcome::Claimed)
        | (Kind::IncomingHtlc, Outcome::Unclaimed | Outcome::Timeout | Outcome::Abandoned) => {
            Disposition::Peer
        }
        (Kind::Commit, Outcome::FirstStage | Outcome::Timeout) => Disposition::Unsupported,
    }
}

#[doc = r" The second-stage transactions of our offered HTLCs that the peer claimed with the preimage."]
#[doc = r""]
#[doc = r" LND reports the peer's claim of an offered HTLC on our commitment as `OUTGOING_HTLC` `CLAIMED`"]
#[doc = r" at the output of the HTLC-timeout transaction (`txid:0`), the claim outpoint of a second-level"]
#[doc = r" resolution, not at the commitment output. A `FIRST_STAGE` resolution of the same kind naming that"]
#[doc = r" transaction identifies the commitment HTLC output it stands for."]
pub(super) fn peer_claimed_second_stages(channel: &LndClosedChannel) -> Vec<Txid> {
    channel
        .resolutions
        .iter()
        .filter(|claimed| {
            claimed.kind == Kind::OutgoingHtlc
                && claimed.outcome == Outcome::Claimed
                && claimed.outpoint.txid != channel.closing_txid
        })
        .map(|claimed| claimed.outpoint.txid)
        .filter(|txid| {
            channel.resolutions.iter().any(|stage| {
                stage.kind == Kind::OutgoingHtlc
                    && stage.outcome == Outcome::FirstStage
                    && stage.sweep_txid == Some(*txid)
            })
        })
        .collect()
}

#[doc = r" Whether LND reports this resolution on the delayed output of a second-stage"]
#[doc = r" transaction: an HTLC resolution, outside the closing transaction, on a"]
#[doc = r" transaction a `FIRST_STAGE` resolution of the same kind names."]
pub(super) fn continues_second_stage(
    channel: &LndClosedChannel,
    resolution: &LndResolution,
) -> bool {
    let txid = resolution.outpoint.txid;
    txid != channel.closing_txid
        && disposition(resolution) == Disposition::Claim
        && channel.resolutions.iter().any(|stage| {
            disposition(stage) == Disposition::SecondStage
                && stage.kind == resolution.kind
                && stage.sweep_txid == Some(txid)
        })
}

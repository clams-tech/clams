#![doc = "Planning of LND channel closes from node records."]
use std::collections::BTreeSet;

use bitcoin::{OutPoint, Transaction, Txid};
use clams_source::closing::{ClosingInitiator, NativeCloseType};
use clams_source::routing::{NativeResolutionOutcome, NativeResolutionType};

use super::resolution::{
    Disposition, continues_second_stage, disposition, peer_claimed_second_stages,
};
use super::review::{LndResolutionReview, LndReview};
use super::types::{LndCloseFacts, LndLifecycle, LndLifecycleError, LndResolution};

mod balance;
mod journal;
mod outputs;

use balance::{bound_to_transaction, running_balance_msats};
use journal::journal;

type Reviewed<T> = Result<T, LndReview>;
type Outputs = Vec<(OutPoint, u64)>;

#[doc = r" Value LND commits to each anchor output."]
pub(super) const ANCHOR_SATS: u64 = 330;

#[doc = r" Owned close outputs LND attributes through its resolutions."]
#[derive(Default)]
struct Attributed {
    claims: Outputs,
    anchors: Outputs,
    lost_anchors: Outputs,
    owned_sats: u64,
    positions: BTreeSet<OutPoint>,
}

#[doc = r" Plans the journal for the transaction that closed one LND channel."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns exact arithmetic overflow or a deterministic planning failure."]
pub fn prepare_lnd_close(facts: LndCloseFacts<'_>) -> Result<LndLifecycle, LndLifecycleError> {
    Ok(plan(facts)?.unwrap_or_else(LndLifecycle::NeedsReview))
}

fn plan(facts: LndCloseFacts<'_>) -> Result<Reviewed<LndLifecycle>, LndLifecycleError> {
    let channel = facts.channel;
    let txid = facts.transaction.compute_txid();
    if channel.close_type == NativeCloseType::Breach {
        return super::breach::plan(facts, txid);
    }
    let local_opener = match admit(facts, txid) {
        Ok(local_opener) => local_opener,
        Err(review) => return Ok(Err(review)),
    };
    let attributed = match attribute(facts, txid)? {
        Ok(attributed) => attributed,
        Err(review) => return Ok(Err(review)),
    };
    let direct = wallet_outputs(facts, txid);
    let direct_sats = total(direct.iter().map(|(_, sats)| *sats))?;
    let unattributed_anchors = match outputs::explain(facts, &attributed) {
        Ok(anchors) => anchors,
        Err(review) => return Ok(Err(review)),
    };
    let balance_msats = match running_balance_msats(facts, local_opener)? {
        Ok(balance_msats) => balance_msats,
        Err(review) => return Ok(Err(review)),
    };
    let balance_msats = bound_to_transaction(
        facts,
        local_opener,
        &attributed,
        direct_sats,
        &unattributed_anchors,
        balance_msats,
    )?;
    if balance_msats == 0 && add(attributed.owned_sats, direct_sats)? == 0 {
        return Ok(Ok(LndLifecycle::NotNodeActivity));
    }
    let release = release(local_opener, attributed, balance_msats);
    journal(facts, txid, release, direct).map(Ok)
}

#[doc = r" What the close releases from Lightning and the claims it leaves."]
pub(super) struct Release {
    #[doc = r" Running channel balance the close removes, in millisatoshis."]
    pub balance_msats: u64,
    #[doc = r" Claims that balance pays for."]
    pub claims: Outputs,
    #[doc = r" Claims the peer funded outside this side's balance."]
    pub peer_funded: Outputs,
}

#[doc = r" The close releases this side's running balance exactly, so whatever of it no owned"]
#[doc = r" output carries is this side's close cost. BOLT 3 deducts the commitment fee and both"]
#[doc = r" anchors from the funder's balance, gives a trimmed HTLC to the miners from its"]
#[doc = r" offerer's balance and rounds each balance output down from millisatoshis; the peer's"]
#[doc = r" share of those never entered this side's balance, so none of it is charged here. The"]
#[doc = r" funder's swept anchor was paid from its balance and is a claim against it. A"]
#[doc = r" non-funder's swept anchor was paid from the peer's balance: a claim held against"]
#[doc = r" channel close clearing, never part of this side's release."]
fn release(local_opener: bool, attributed: Attributed, balance_msats: u64) -> Release {
    let mut claims = attributed.claims;
    if !local_opener {
        return Release {
            balance_msats,
            claims,
            peer_funded: attributed.anchors,
        };
    }
    claims.extend(attributed.anchors);
    Release {
        balance_msats,
        claims,
        peer_funded: Vec::new(),
    }
}

#[doc = r" Admits a supported close of this channel and reports whether this side"]
#[doc = r" opened it. A cooperative close needs no template: this side's running balance"]
#[doc = r" less its owned outputs is its fee and omitted-dust share, whichever side paid."]
fn admit(facts: LndCloseFacts<'_>, txid: Txid) -> Reviewed<bool> {
    let close_type = facts.channel.close_type;
    if !matches!(
        close_type,
        NativeCloseType::Cooperative | NativeCloseType::LocalForce | NativeCloseType::RemoteForce
    ) {
        return Err(LndReview::CloseTypeUnsupported);
    }
    if !closes_channel(facts, txid) {
        return Err(LndReview::CloseChannelUnknown);
    }
    match facts.channel.opener {
        ClosingInitiator::Local => Ok(true),
        ClosingInitiator::Remote => Ok(false),
        ClosingInitiator::Both | ClosingInitiator::Unknown => Err(LndReview::OpenerUnsupported),
    }
}

#[doc = r" The row names this transaction, which spends the channel's funding output."]
pub(super) fn closes_channel(facts: LndCloseFacts<'_>, txid: Txid) -> bool {
    facts.channel.closing_txid == txid
        && facts
            .transaction
            .input
            .iter()
            .any(|input| input.previous_output == facts.channel.funding)
}

#[doc = r" Claims and owned value of every resolution the close transaction creates."]
fn attribute(
    facts: LndCloseFacts<'_>,
    txid: Txid,
) -> Result<Reviewed<Attributed>, LndLifecycleError> {
    let mut attributed = Attributed::default();
    let peer_claimed = peer_claimed_second_stages(facts.channel);
    for resolution in &facts.channel.resolutions {
        let mut kind = disposition(resolution);
        if resolution.outpoint.txid != txid
            && peer_claimed.contains(&resolution.outpoint.txid)
            && kind == Disposition::Peer
        {
            continue;
        }
        if kind == Disposition::SecondStage
            && resolution
                .sweep_txid
                .is_some_and(|stage| peer_claimed.contains(&stage))
        {
            kind = Disposition::Peer;
        }
        let point = resolution.outpoint;
        if let Some(review) = unresolved(facts, resolution, kind) {
            return Ok(Err(review));
        }
        if continues_second_stage(facts.channel, resolution) {
            continue;
        }
        let sats = match place(facts, txid, resolution, kind, &mut attributed.positions) {
            Ok(sats) => sats,
            Err(review) => return Ok(Err(LndReview::Resolution(review))),
        };
        match kind {
            Disposition::Claim | Disposition::SecondStage => {
                attributed.claims.push((point, sats));
                attributed.owned_sats = add(attributed.owned_sats, sats)?;
            }
            Disposition::AnchorClaim => attributed.anchors.push((point, sats)),
            Disposition::Anchor => attributed.lost_anchors.push((point, sats)),
            Disposition::Peer
            | Disposition::HtlcUnresolved
            | Disposition::CommitUnresolved
            | Disposition::Unsupported => {}
        }
    }
    Ok(Ok(attributed))
}

#[doc = r" Places a resolution on one distinct, non-wallet output of the closing"]
#[doc = r" transaction and returns that output's on-chain value, which wins over the"]
#[doc = r" amount LND reports."]
fn place(
    facts: LndCloseFacts<'_>,
    txid: Txid,
    resolution: &LndResolution,
    kind: Disposition,
    positions: &mut BTreeSet<OutPoint>,
) -> Result<u64, LndResolutionReview> {
    let reported = resolution.outpoint;
    let outpoint = if reported.txid == txid {
        reported
    } else {
        incoming_htlc_output(facts, txid, resolution, kind)
            .ok_or(LndResolutionReview::Unsupported { outpoint: reported })?
    };
    let Some(sats) = output_value(facts.transaction, outpoint).filter(|sats| *sats > 0) else {
        return Err(LndResolutionReview::Unsupported { outpoint });
    };
    if !positions.insert(outpoint) {
        return Err(LndResolutionReview::Unsupported { outpoint });
    }
    if facts.wallet_outputs.contains(&outpoint) {
        return Err(LndResolutionReview::PaysWallet {
            vout: outpoint.vout,
        });
    }
    Ok(sats)
}

#[doc = r" The closing-transaction output an incoming HTLC stands for when LND reports it at the"]
#[doc = r" output of its second-level transaction: the one closing output carrying its value,"]
#[doc = r" or `None` when no output or more than one does."]
fn incoming_htlc_output(
    facts: LndCloseFacts<'_>,
    txid: Txid,
    resolution: &LndResolution,
    kind: Disposition,
) -> Option<OutPoint> {
    if kind != Disposition::Peer || resolution.kind != NativeResolutionType::IncomingHtlc {
        return None;
    }
    let mut matching = (0_u32..)
        .zip(&facts.transaction.output)
        .filter(|(_, output)| output.value.to_sat() == resolution.amount_sat)
        .map(|(vout, _)| OutPoint::new(txid, vout));
    match (matching.next(), matching.next()) {
        (Some(only), None) => Some(only),
        (Some(_) | None, _) => None,
    }
}

#[doc = r" The review for a resolution this side cannot plan: an unsupported or"]
#[doc = r" unresolved outcome, a second-stage HTLC transaction on the peer's"]
#[doc = r" commitment, where BOLT 5 has this side spend HTLC outputs directly, or an"]
#[doc = r" `UNCLAIMED` commitment output no retained wallet transaction spends. LND"]
#[doc = r" reports its own swept `to_local` as `UNCLAIMED`, so the wallet spend, not"]
#[doc = r" the reported `sweep_txid`, proves this side claimed it."]
fn unresolved(
    facts: LndCloseFacts<'_>,
    resolution: &LndResolution,
    kind: Disposition,
) -> Option<LndReview> {
    let outpoint = resolution.outpoint;
    let review = match kind {
        Disposition::Unsupported => LndResolutionReview::Unsupported { outpoint },
        Disposition::HtlcUnresolved => LndResolutionReview::HtlcOutcomeUnresolved { outpoint },
        Disposition::CommitUnresolved => LndResolutionReview::CommitOutcomeUnresolved { outpoint },
        Disposition::SecondStage if facts.channel.close_type == NativeCloseType::RemoteForce => {
            LndResolutionReview::RemoteFirstStageReported { outpoint }
        }
        Disposition::Claim
            if resolution.kind == NativeResolutionType::Commit
                && resolution.outcome == NativeResolutionOutcome::Unclaimed
                && !facts.wallet_spent.contains(&outpoint) =>
        {
            LndResolutionReview::CommitOutcomeUnresolved { outpoint }
        }
        Disposition::Claim
        | Disposition::SecondStage
        | Disposition::Peer
        | Disposition::AnchorClaim
        | Disposition::Anchor => return None,
    };
    Some(LndReview::Resolution(review))
}

fn wallet_outputs(facts: LndCloseFacts<'_>, txid: Txid) -> Outputs {
    (0_u32..)
        .zip(&facts.transaction.output)
        .map(|(vout, output)| (OutPoint::new(txid, vout), output.value.to_sat()))
        .filter(|(point, _)| facts.wallet_outputs.contains(point))
        .collect()
}

pub(super) fn output_value(transaction: &Transaction, point: OutPoint) -> Option<u64> {
    (0_u32..)
        .zip(&transaction.output)
        .find(|(vout, _)| *vout == point.vout)
        .map(|(_, output)| output.value.to_sat())
}

fn add(left: u64, right: u64) -> Result<u64, LndLifecycleError> {
    left.checked_add(right)
        .ok_or(LndLifecycleError::AmountOverflow)
}

pub(super) fn total(values: impl IntoIterator<Item = u64>) -> Result<u64, LndLifecycleError> {
    values.into_iter().try_fold(0_u64, add)
}

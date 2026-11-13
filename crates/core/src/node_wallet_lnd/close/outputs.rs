#![doc = "Explanation of LND close transaction outputs."]
use bitcoin::OutPoint;
use clams_source::closing::NativeCloseType;

use super::super::review::LndReview;
use super::super::types::LndCloseFacts;
use super::{ANCHOR_SATS, Attributed, Outputs, Reviewed};

#[doc = r" Explains every closing output no resolution or wallet output accounts for."]
#[doc = r""]
#[doc = r" BOLT 3 gives a commitment at most two anchors, this side's main output,"]
#[doc = r" the peer's main output and one output per untrimmed HTLC, and BOLT 2 gives"]
#[doc = r" a cooperative close one output per side. LND reports a resolution for each"]
#[doc = r" HTLC and for this side's outputs, so after them and the anchors identified"]
#[doc = r" by value at most one output is left: the peer's balance, which no closed"]
#[doc = r" row reports and which is assumed for a commitment. A second leftover"]
#[doc = r" output is not explained and is never absorbed as the peer's. Every"]
#[doc = r" anchor identified by value is named, whichever side opened the channel."]
pub(super) fn explain(facts: LndCloseFacts<'_>, attributed: &Attributed) -> Reviewed<Outputs> {
    let commitment = facts.channel.close_type != NativeCloseType::Cooperative;
    let (anchors, leftover): (Outputs, Outputs) = unattributed(facts, attributed)
        .into_iter()
        .partition(|(_, sats)| commitment && *sats == ANCHOR_SATS);
    let anchor_count = anchors
        .len()
        .saturating_add(attributed.anchors.len())
        .saturating_add(attributed.lost_anchors.len());
    if anchor_count > 2 {
        return Err(LndReview::AnchorsUnidentified);
    }
    if let Some((extra, _)) = leftover.get(1) {
        return Err(LndReview::CommitmentOutputUnexplained { vout: extra.vout });
    }
    Ok(anchors)
}

#[doc = r" Closing outputs neither a resolution nor the wallet explains."]
fn unattributed(facts: LndCloseFacts<'_>, attributed: &Attributed) -> Outputs {
    let txid = facts.transaction.compute_txid();
    (0_u32..)
        .zip(&facts.transaction.output)
        .map(|(vout, output)| (OutPoint::new(txid, vout), output.value.to_sat()))
        .filter(|(point, _)| {
            !attributed.positions.contains(point) && !facts.wallet_outputs.contains(point)
        })
        .collect()
}

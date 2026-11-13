#![doc = "Running balance of a closed LND channel, summed from its archived history."]

use super::super::review::LndReview;
use super::super::types::{LndChannelHistory, LndCloseFacts, LndLifecycleError};
use super::Reviewed;

#[doc = r" This side's balance in the channel when it closed, in millisatoshis."]
#[doc = r""]
#[doc = r" BOLT 2 opens a single-funded channel with the whole capacity on the funder's side less"]
#[doc = r" its `push_msat`, and the push on the peer's; the opening books the same. Every settled"]
#[doc = r" invoice HTLC and incoming forward adds what arrived on the channel, and every succeeded"]
#[doc = r" payment attempt and outgoing forward takes what left it, fees included. For the funder"]
#[doc = r" this balance still holds the commitment fee and both anchors, which BOLT 3 deducts from"]
#[doc = r" its side. A missing history, or one that spends more than the channel held, stays in review."]
pub(super) fn running_balance_msats(
    facts: LndCloseFacts<'_>,
    local_opener: bool,
) -> Result<Reviewed<u64>, LndLifecycleError> {
    let Some(history) = facts.history else {
        return Ok(Err(LndReview::ChannelBalanceUnavailable));
    };
    let Some(opening) = opening_msats(facts.channel.capacity_sat, local_opener, history) else {
        return Ok(Err(LndReview::ChannelBalanceUnavailable));
    };
    let credited = [history.received_msat, history.forwarded_in_msat]
        .into_iter()
        .try_fold(opening, u64::checked_add)
        .ok_or(LndLifecycleError::AmountOverflow)?;
    let debited = history
        .paid_msat
        .checked_add(history.forwarded_out_msat)
        .ok_or(LndLifecycleError::AmountOverflow)?;
    Ok(credited
        .checked_sub(debited)
        .ok_or(LndReview::ChannelBalanceUnavailable))
}

#[doc = r" This side's opening balance, or `None` when the push exceeds the capacity."]
fn opening_msats(capacity_sat: u64, local_opener: bool, history: LndChannelHistory) -> Option<u64> {
    let push = history.push_sat.unwrap_or(0).checked_mul(1_000)?;
    if local_opener {
        capacity_sat.checked_mul(1_000)?.checked_sub(push)
    } else {
        Some(push)
    }
}

#![doc = "Posting plan for a channel close."]
use super::{
    AccountRole, AssetId, BTreeMap, ChannelClose, ChannelPlanError, ChannelPlanOutcome,
    ChannelPosting, ChannelReviewReason, ChannelSkipReason, CloseAggregateIdentity,
    CloseAllocation, CloseOutputIdentity, EntrySide, LifecycleJournal, PartySide, add,
    close_aggregate_line_stem, close_fee_line_stem, close_output_line_stem, intent, journal_value,
    plan, preflight, sats_to_msats, shared_claim_output_line_stem, validate_close,
};
use crate::channel::CloseParty;

struct ClosePartyContext<'a> {
    close: &'a ChannelClose,
    party: &'a CloseParty,
    asset: AssetId,
}

impl ClosePartyContext<'_> {
    #[doc = r" The instrument of the closing channel as held by `wallet`."]
    fn in_channel(&self, wallet: clams_ledger::ConnectionId) -> clams_ledger::Instrument {
        crate::instruments::channel(wallet, self.close.funding_outpoint)
    }
}

#[doc = r" Plans a cooperative, current commitment, or revoked commitment close."]
#[doc = r""]
#[doc = r" Direct wallet outputs and encumbered claims are recognized from actual"]
#[doc = r" transaction outputs. Negotiated mining fee, omitted output principal,"]
#[doc = r" whole-satoshi dust loss, and sub-satoshi"]
#[doc = r" rounding loss must be allocated separately. Rounding/dust uses a separate"]
#[doc = r" `channel.rounding` journal while all plans together remove each closing"]
#[doc = r" balance from `LightningAsset` exactly once."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`ChannelPlanError`] if exact arithmetic, fact validation, or"]
#[doc = r" deterministic identifier construction fails."]
pub fn plan_channel_close(
    close: &ChannelClose,
    asset: AssetId,
) -> Result<ChannelPlanOutcome, ChannelPlanError> {
    let preflight = match preflight(&close.transaction, true) {
        Ok(preflight) => preflight,
        Err(review) => return Ok(ChannelPlanOutcome::NeedsReview(review)),
    };
    let Some(timestamp) = preflight.timestamp else {
        return Ok(ChannelPlanOutcome::NeedsReview(
            super::ChannelReviewReason::Unconfirmed,
        ));
    };
    let parties = match validate_close(close, &preflight.inputs, &preflight.outputs)? {
        Ok(parties) => parties,
        Err(review) => return Ok(ChannelPlanOutcome::NeedsReview(review)),
    };

    let mut posting_state = ClosePostings::default();
    for party in &close.parties {
        let context = ClosePartyContext {
            close,
            party,
            asset,
        };
        let mut totals = PartyTotals::default();
        for allocation in &party.allocations {
            if let Some(review) = append_allocation(
                &context,
                parties,
                &preflight.outputs,
                allocation,
                &mut totals,
                &mut posting_state,
            )? {
                return Ok(ChannelPlanOutcome::NeedsReview(review));
            }
        }
        append_party_totals(&context, &totals, &mut posting_state)?;
    }

    let ClosePostings {
        mut regular_postings,
        rounding_postings,
        shared_claim_funding,
    } = posting_state;
    append_shared_claim_postings(
        close,
        parties,
        asset,
        shared_claim_funding,
        &mut regular_postings,
    )?;

    let mut plans = Vec::new();
    if !regular_postings.is_empty() {
        plans.push(plan(
            journal_value(
                &close.transaction,
                LifecycleJournal::Close {
                    channel_id: &close.channel_id,
                },
            ),
            timestamp,
            crate::ChannelActivityKind::Close,
            regular_postings,
        )?);
    }
    if !rounding_postings.is_empty() {
        plans.push(plan(
            journal_value(
                &close.transaction,
                LifecycleJournal::Rounding {
                    channel_id: &close.channel_id,
                },
            ),
            timestamp,
            crate::ChannelActivityKind::Rounding,
            rounding_postings,
        )?);
    }
    if plans.is_empty() {
        Ok(ChannelPlanOutcome::Skipped(ChannelSkipReason::NoOwnedValue))
    } else {
        Ok(ChannelPlanOutcome::Planned(plans))
    }
}

fn append_shared_claim_postings(
    close: &ChannelClose,
    parties: super::PartyPair<'_, CloseParty>,
    asset: AssetId,
    shared_claim_funding: BTreeMap<(u32, PartySide), (u64, u64)>,
    regular_postings: &mut Vec<ChannelPosting>,
) -> Result<(), ChannelPlanError> {
    for ((vout, beneficiary), (amount_msats, external_msats)) in shared_claim_funding {
        if amount_msats == 0 {
            continue;
        }
        let Some(beneficiary_wallet) = parties.get(beneficiary).party.lightning_wallet() else {
            continue;
        };
        let stem = shared_claim_output_line_stem(&close.channel_id, beneficiary, vout);
        let in_channel = crate::instruments::channel(beneficiary_wallet, close.funding_outpoint);
        regular_postings.push(intent(
            format!("{stem}:owner:{beneficiary_wallet}:shared-claim"),
            in_channel,
            asset,
            EntrySide::Debit,
            amount_msats,
            AccountRole::ChannelClaim,
        )?);
        if external_msats > 0 {
            regular_postings.push(intent(
                format!("{stem}:owner:{beneficiary_wallet}:external-source"),
                in_channel,
                asset,
                EntrySide::Credit,
                external_msats,
                AccountRole::Counterparty,
            )?);
        }
    }
    Ok(())
}

#[derive(Default)]
struct PartyTotals {
    regular: u64,
    miner_fee: u64,
    rounding: u64,
    subsatoshi_burn: u64,
    dust_burn: u64,
}

#[derive(Default)]
struct ClosePostings {
    regular_postings: Vec<ChannelPosting>,
    rounding_postings: Vec<ChannelPosting>,
    shared_claim_funding: BTreeMap<(u32, PartySide), (u64, u64)>,
}
mod allocations;
use allocations::{append_allocation, append_party_totals};

mod outputs;
use outputs::{OwnedOutput, append_funded_claim, append_owned_output};

#![doc = r" Stable identities for channel lifecycle journals and allocated fee lines."]

use std::collections::BTreeMap;

use crate::bitcoin::{Network, Txid};
use clams_ledger::ConnectionId;

use super::{
    ChannelId, ChannelTransaction, FeeAllocation, FeeSource, FeeTreatment, LifecycleFactsError,
    OpeningPush, PartySide, PushTreatment,
};

#[doc = r" One lifecycle journal emitted from an on-chain transaction."]
#[derive(Clone, Copy)]
pub(super) enum LifecycleJournal<'a> {
    #[doc = r" Funding and fee journal for one on-chain opening transaction."]
    Open,
    #[doc = r" All opening pushes for one channel in a funding transaction."]
    Push {
        #[doc = r" Source-stable channel identity, independent of accounting policy."]
        channel_id: &'a ChannelId,
    },
    #[doc = r" Principal and fee journal for a close transaction."]
    Close {
        #[doc = r" Channel whose balance is being closed."]
        channel_id: &'a ChannelId,
    },
    #[doc = r" Rounding and dust journal paired with a close transaction."]
    Rounding {
        #[doc = r" Channel whose balance supplied the rounded or burned value."]
        channel_id: &'a ChannelId,
    },
}

#[doc = r" Returns a network-qualified, source-transaction-stable lifecycle identity."]
pub(super) fn journal_value(
    transaction: &ChannelTransaction,
    lifecycle: LifecycleJournal<'_>,
) -> String {
    let network = transaction.transaction().network();
    let txid = transaction.txid();
    match lifecycle {
        LifecycleJournal::Open => transaction_journal(network, "open", txid),
        LifecycleJournal::Push { channel_id } => push_journal(network, txid, channel_id),
        LifecycleJournal::Close { channel_id } => format!(
            "{}:channel:{}",
            transaction_journal(network, "close", txid),
            opaque(channel_id.as_str())
        ),
        LifecycleJournal::Rounding { channel_id } => format!(
            "{}:channel:{}",
            transaction_journal(network, "rounding", txid),
            opaque(channel_id.as_str())
        ),
    }
}

#[doc = r" Returns the identity of all opening pushes of one channel funded in `txid`."]
pub(super) fn push_journal(network: Network, txid: Txid, channel_id: &ChannelId) -> String {
    format!(
        "{}:channel:{}",
        transaction_journal(network, "push", txid),
        opaque(channel_id.as_str())
    )
}

#[doc = r" Combines equivalent opening pushes in stable semantic-key order."]
pub(super) fn canonical_pushes(
    pushes: &[OpeningPush],
) -> Result<Vec<OpeningPush>, LifecycleFactsError> {
    let mut totals = BTreeMap::<(PartySide, PartySide, CanonicalPushTreatment), u64>::new();
    for push in pushes {
        let total = totals
            .entry((push.from, push.to, push.treatment.into()))
            .or_default();
        *total =
            total
                .checked_add(push.amount_msats)
                .ok_or(LifecycleFactsError::AmountOverflow {
                    calculation: "canonical opening pushes",
                })?;
    }
    Ok(totals
        .into_iter()
        .map(|((from, to, treatment), amount_msats)| OpeningPush {
            from,
            to,
            amount_msats,
            treatment: treatment.into(),
        })
        .collect())
}

#[doc = r" Returns the stable semantic stem shared by one canonical push allocation's lines."]
pub(super) fn push_line_stem(
    channel_id: &ChannelId,
    from: PartySide,
    to: PartySide,
    treatment: PushTreatment,
) -> String {
    format!(
        "channel:{}:from:{}:to:{}:treatment:{}",
        opaque(channel_id.as_str()),
        from.label(),
        to.label(),
        push_treatment_label(treatment),
    )
}

#[doc = r" Returns the stable line stem for one canonical fee source and treatment."]
#[doc = r""]
#[doc = r" [`ChannelTransaction`] combines duplicate logical allocations before"]
#[doc = r" planning, so corrected amounts and split-versus-combined source evidence"]
#[doc = r" retain this identity."]
pub(super) fn fee_line_stem(allocation: &FeeAllocation) -> String {
    fee_base(allocation)
}

#[doc = r" Returns a stable line stem for one owned channel balance paying a close fee."]
pub(super) fn close_fee_line_stem(
    channel_id: &ChannelId,
    side: PartySide,
    owner: ConnectionId,
) -> String {
    format!(
        "fee:source:lightning:{}:side:{}:owner:{owner}:treatment:mining",
        opaque(channel_id.as_str()),
        side.label(),
    )
}

#[doc = r" Stable output-backed identity for one close allocation."]
#[derive(Clone, Copy)]
pub(super) enum CloseOutputIdentity {
    #[doc = r" Unencumbered wallet output."]
    Wallet,
    #[doc = r" Explicitly proven unspendable output."]
    Unspendable,
    #[doc = r" Recognized channel claim output."]
    Claim,
    #[doc = r" Conditional claim whose beneficiary is explicit."]
    ConditionalClaim {
        #[doc = r" Side able to claim the output after settlement."]
        beneficiary: PartySide,
    },
    #[doc = r" Claim funded by one side for an explicit beneficiary."]
    FundedClaim {
        #[doc = r" Side able to claim the funded output."]
        beneficiary: PartySide,
    },
}

#[doc = r" Returns a stable close allocation stem tied to its exact transaction output."]
pub(super) fn close_output_line_stem(
    channel_id: &ChannelId,
    side: PartySide,
    identity: CloseOutputIdentity,
    vout: u32,
) -> String {
    let allocation = match identity {
        CloseOutputIdentity::Wallet => "wallet".to_owned(),
        CloseOutputIdentity::Unspendable => "unspendable".to_owned(),
        CloseOutputIdentity::Claim => "claim".to_owned(),
        CloseOutputIdentity::ConditionalClaim { beneficiary } => {
            format!("conditional-claim:beneficiary:{}", beneficiary.label())
        }
        CloseOutputIdentity::FundedClaim { beneficiary } => {
            format!("funded-claim:beneficiary:{}", beneficiary.label())
        }
    };
    format!(
        "channel:{}:side:{}:allocation:{allocation}:vout:{vout}",
        opaque(channel_id.as_str()),
        side.label(),
    )
}

#[doc = r" Returns one source-independent identity for a jointly funded shared claim."]
pub(super) fn shared_claim_output_line_stem(
    channel_id: &ChannelId,
    beneficiary: PartySide,
    vout: u32,
) -> String {
    format!(
        "channel:{}:beneficiary:{}:allocation:shared-claim:vout:{vout}",
        opaque(channel_id.as_str()),
        beneficiary.label(),
    )
}

#[doc = r" Stable aggregate identity for close lines without an output reference."]
#[derive(Clone, Copy)]
pub(super) enum CloseAggregateIdentity {
    #[doc = r" Channel balance removed by ordinary close allocations."]
    LightningClose,
    #[doc = r" Channel balance removed by rounding and dust."]
    LightningRounding,
    #[doc = r" Exact fee supplied by sub-satoshi rounding loss."]
    RoundingFee,
    #[doc = r" Exact fee supplied by whole-satoshi dust loss."]
    DustFee,
}

#[doc = r" Returns a stable source, side, role, and treatment based close line stem."]
pub(super) fn close_aggregate_line_stem(
    channel_id: &ChannelId,
    side: PartySide,
    owner: ConnectionId,
    identity: CloseAggregateIdentity,
) -> String {
    let (role, treatment) = match identity {
        CloseAggregateIdentity::LightningClose => ("lightning", "close"),
        CloseAggregateIdentity::LightningRounding => ("lightning", "rounding"),
        CloseAggregateIdentity::RoundingFee => ("fee", "rounding"),
        CloseAggregateIdentity::DustFee => ("fee", "dust"),
    };
    format!(
        "channel:{}:side:{}:owner:{owner}:role:{role}:treatment:{treatment}",
        opaque(channel_id.as_str()),
        side.label(),
    )
}

fn transaction_journal(network: Network, lifecycle: &str, txid: Txid) -> String {
    format!("channel:{network}:{lifecycle}:{txid}")
}

fn fee_base(allocation: &FeeAllocation) -> String {
    let source = match &allocation.source {
        FeeSource::Wallet(wallet) => format!("wallet:{wallet}"),
        FeeSource::ClaimOwner(owner) => format!("claim-owner:{owner}"),
        FeeSource::Lightning { channel_id, owner } => {
            format!("lightning:{}:owner:{owner}", opaque(channel_id.as_str()))
        }
        FeeSource::Claim {
            channel_id,
            owner,
            previous_output,
        } => format!(
            "claim:{}:owner:{owner}:outpoint:{previous_output}",
            opaque(channel_id.as_str())
        ),
        FeeSource::External => "external".to_owned(),
        FeeSource::Unknown => "unknown".to_owned(),
    };
    format!(
        "fee:source:{source}:treatment:{}",
        treatment(allocation.treatment)
    )
}

const fn treatment(treatment: FeeTreatment) -> &'static str {
    match treatment {
        FeeTreatment::Mining => "mining",
        FeeTreatment::Burn => "burn",
    }
}

const fn push_treatment_label(treatment: PushTreatment) -> &'static str {
    match treatment {
        PushTreatment::Counterparty => "counterparty",
        PushTreatment::LiquidityFee => "liquidity-fee",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CanonicalPushTreatment {
    Counterparty,
    LiquidityFee,
}

impl From<PushTreatment> for CanonicalPushTreatment {
    fn from(value: PushTreatment) -> Self {
        match value {
            PushTreatment::Counterparty => Self::Counterparty,
            PushTreatment::LiquidityFee => Self::LiquidityFee,
        }
    }
}

impl From<CanonicalPushTreatment> for PushTreatment {
    fn from(value: CanonicalPushTreatment) -> Self {
        match value {
            CanonicalPushTreatment::Counterparty => Self::Counterparty,
            CanonicalPushTreatment::LiquidityFee => Self::LiquidityFee,
        }
    }
}

fn opaque(value: &str) -> String {
    format!("{}:{value}", value.len())
}

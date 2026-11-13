#![doc = "Purpose policy validation of channel transaction facts."]
mod dispositions;

use super::{
    ClaimAccounting, ClaimKind, ConnectionId, FeeAllocation, InputDisposition, InputPurpose,
    InputRole, LifecycleFactsError, OutputDisposition, OutputPurpose, OutputRole, Ownership,
    ResolvedBitcoinTransaction, SettlementLinkId, SpecializedPurpose,
};

#[doc = r" How unresolved Bitcoin purposes may be read as ordinary channel values."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PurposePolicy {
    #[doc = r" Every role must match its fact's exact purpose."]
    Exact,
    #[doc = r" The node reports this wallet funded the channel, so its exact `Owned`"]
    #[doc = r" values may be ordinary wallet inputs or change."]
    NodeWalletFunder(ConnectionId),
    #[doc = r" The node reports this wallet and a peer funded the channel together, so"]
    #[doc = r" both readings apply."]
    NodeWalletDualFunder(ConnectionId),
}

impl PurposePolicy {
    const fn funder(self) -> Option<ConnectionId> {
        match self {
            Self::NodeWalletFunder(wallet) | Self::NodeWalletDualFunder(wallet) => Some(wallet),
            Self::Exact => None,
        }
    }

    const fn peer(self) -> bool {
        matches!(self, Self::NodeWalletDualFunder(_))
    }
}

pub(super) fn validate_input_dispositions(
    transaction: &ResolvedBitcoinTransaction,
    dispositions: &[InputDisposition],
    policy: PurposePolicy,
) -> Result<(), LifecycleFactsError> {
    dispositions::validate_dispositions(transaction.inputs(), dispositions, policy)
}
pub(super) fn validate_output_dispositions(
    transaction: &ResolvedBitcoinTransaction,
    dispositions: &[OutputDisposition],
    policy: PurposePolicy,
) -> Result<(), LifecycleFactsError> {
    dispositions::validate_dispositions(transaction.outputs(), dispositions, policy)
}

fn node_wallet_input_wallet_purpose(
    purpose: InputPurpose,
    amount_known: bool,
    ownership: Ownership,
    role: &InputRole,
    policy: PurposePolicy,
) -> bool {
    let funder = policy.funder().is_some_and(|wallet| {
        ownership == Ownership::Owned(wallet) && *role == InputRole::Wallet(wallet)
    });
    let peer =
        policy.peer() && !matches!(ownership, Ownership::Owned(_)) && *role == InputRole::External;
    purpose == InputPurpose::Unknown && amount_known && (funder || peer)
}

fn node_wallet_output_wallet_purpose(
    purpose: OutputPurpose,
    amount_sats: u64,
    ownership: Ownership,
    role: &OutputRole,
    policy: PurposePolicy,
) -> bool {
    let funder = policy.funder().is_some_and(|wallet| {
        ownership == Ownership::Owned(wallet) && *role == OutputRole::Wallet(wallet)
    });
    let peer =
        policy.peer() && !matches!(ownership, Ownership::Owned(_)) && *role == OutputRole::External;
    purpose == OutputPurpose::Unknown && amount_sats > 0 && (funder || peer)
}
pub(super) fn validate_claim_accounting(
    kind: ClaimKind,
    settlement_link: Option<&SettlementLinkId>,
    accounting: ClaimAccounting,
    is_output: bool,
    location: &str,
) -> Result<(), LifecycleFactsError> {
    let htlc = matches!(
        kind,
        ClaimKind::OfferedHtlc
            | ClaimKind::ReceivedHtlc
            | ClaimKind::HtlcSuccess
            | ClaimKind::HtlcTimeout
    );
    let valid = match accounting {
        ClaimAccounting::Recognized => true,
        ClaimAccounting::PendingIncoming => htlc && settlement_link.is_some(),
        ClaimAccounting::ConsumedBySettlement => !is_output && htlc && settlement_link.is_some(),
    };
    if !valid {
        return Err(LifecycleFactsError::InvalidClaimAccounting {
            location: location.to_owned(),
        });
    }
    Ok(())
}
pub(super) fn validate_fee_allocations(
    allocations: &[FeeAllocation],
) -> Result<(), LifecycleFactsError> {
    for (index, allocation) in allocations.iter().enumerate() {
        if allocation.amount_msats == 0 {
            return Err(LifecycleFactsError::ZeroFeeAllocation { index });
        }
    }
    Ok(())
}
pub(super) const fn input_purpose(role: &InputRole) -> InputPurpose {
    match role {
        InputRole::Wallet(_) | InputRole::External => InputPurpose::Ordinary,
        InputRole::Funding(_) => InputPurpose::Specialized(SpecializedPurpose::ChannelFunding),
        InputRole::Claim { kind, .. } => InputPurpose::Specialized(claim_purpose(*kind)),
        InputRole::Penalty { .. } => InputPurpose::Specialized(SpecializedPurpose::ChannelClaim),
        InputRole::Unknown => InputPurpose::Unknown,
    }
}
pub(super) const fn output_purpose(role: &OutputRole) -> OutputPurpose {
    match role {
        OutputRole::Wallet(_) | OutputRole::External => OutputPurpose::Ordinary,
        OutputRole::Funding(_) => OutputPurpose::Specialized(SpecializedPurpose::ChannelFunding),
        OutputRole::Claim { kind, .. } => OutputPurpose::Specialized(claim_purpose(*kind)),
        OutputRole::Unspendable => OutputPurpose::Burn,
        OutputRole::Unknown => OutputPurpose::Unknown,
    }
}
pub(super) const fn claim_purpose(kind: ClaimKind) -> SpecializedPurpose {
    match kind {
        ClaimKind::OfferedHtlc
        | ClaimKind::ReceivedHtlc
        | ClaimKind::HtlcSuccess
        | ClaimKind::HtlcTimeout => SpecializedPurpose::ChannelHtlc,
        ClaimKind::LocalAnchor | ClaimKind::SharedAnchor => SpecializedPurpose::ChannelAnchor,
        ClaimKind::DelayedLocal | ClaimKind::DelayedRemote | ClaimKind::PenaltyPrincipal => {
            SpecializedPurpose::ChannelClaim
        }
    }
}
pub(super) fn transaction_fee(
    transaction: &ResolvedBitcoinTransaction,
) -> Result<Option<u64>, LifecycleFactsError> {
    let input_amounts = transaction
        .inputs()
        .iter()
        .map(crate::bitcoin::InputFact::amount_sats)
        .collect::<Option<Vec<_>>>();
    let Some(input_amounts) = input_amounts else {
        return Ok(None);
    };
    let inputs_sats = checked_sum(input_amounts, "transaction inputs")?;
    let outputs_sats = checked_sum(
        transaction
            .outputs()
            .iter()
            .map(crate::bitcoin::OutputFact::amount_sats),
        "transaction outputs",
    )?;
    let Some(fee_sats) = inputs_sats.checked_sub(outputs_sats) else {
        return Err(LifecycleFactsError::OutputsExceedInputs {
            inputs_sats,
            outputs_sats,
        });
    };
    Ok(Some(fee_sats))
}
pub(crate) fn checked_sum(
    values: impl IntoIterator<Item = u64>,
    calculation: &'static str,
) -> Result<u64, LifecycleFactsError> {
    values.into_iter().try_fold(0_u64, |sum, value| {
        sum.checked_add(value)
            .ok_or(LifecycleFactsError::AmountOverflow { calculation })
    })
}

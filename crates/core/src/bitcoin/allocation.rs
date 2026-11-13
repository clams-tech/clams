#![doc = "Applies explicit user allocation claims through the existing Bitcoin value-allocation owner."]

use bitcoin::{OutPoint, Txid};
use clams_bitcoin::{EvidenceRef, policy::Allocation};
use clams_journal::bitcoin::{
    CollaborativeAllocation, InternalValueAllocation, LocalValueAllocation, OutsideScopeAllocation,
};

use super::BitcoinNormalizationError;

#[doc = "One explicit user allocation and the policy record that supplies it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AllocationClaim {
    #[doc = "Principal, fee, burn and missing external input amounts chosen by the user."]
    pub value: Allocation,
    #[doc = "The existing connection-policy evidence reference."]
    pub evidence: EvidenceRef,
}

#[doc = "Converts explicit policy shares using the existing collaborative-allocation rules."]
#[doc = "# Errors"]
#[doc = "Rejects invalid wallet identities or inconsistent principal, fee and burn shares."]
pub fn policy_allocation(
    value: &Allocation,
    txid: Txid,
) -> Result<CollaborativeAllocation, BitcoinNormalizationError> {
    let local = value
        .wallets
        .iter()
        .map(|(owner, share)| {
            Ok(LocalValueAllocation::new(
                wallet(owner)?,
                share.received_sats,
                share.paid_sats,
                share.fee_sats,
                share.burn_sats,
            ))
        })
        .collect::<Result<Vec<_>, BitcoinNormalizationError>>()?;
    let internal = value
        .internal
        .iter()
        .map(|transfer| {
            Ok(InternalValueAllocation::new(
                wallet(&transfer.from)?,
                wallet(&transfer.to)?,
                transfer.amount_sats,
            ))
        })
        .collect::<Result<Vec<_>, BitcoinNormalizationError>>()?;
    CollaborativeAllocation::try_new(
        local,
        internal,
        OutsideScopeAllocation::new(
            value.outside.received_sats,
            value.outside.paid_sats,
            value.outside.fee_sats,
            value.outside.burn_sats,
        ),
    )
    .map_err(|source| BitcoinNormalizationError::InvalidTransactionFacts { txid, source })
}

pub(super) fn external_amount(claim: &AllocationClaim, outpoint: OutPoint) -> Option<u64> {
    claim.value.prevouts.get(&outpoint.to_string()).copied()
}

fn wallet(value: &str) -> Result<clams_ledger::ConnectionId, BitcoinNormalizationError> {
    value
        .parse()
        .map_err(|source| BitcoinNormalizationError::AllocationWallet {
            value: value.to_owned(),
            source,
        })
}

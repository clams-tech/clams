#![doc = "Validates a wallet connection's Bitcoin policy and turns it into the archive records its archive does not supply."]

mod closing;
mod records;

use clams_bitcoin::archive::{
    ArchiveOutPoint, FundingApplicationLimits, validate_funding_application,
};
use clams_bitcoin::policy::BitcoinWalletPolicy;
use clams_ledger::ConnectionId;

pub(crate) use records::policy_records;

const MAX_ASSERTIONS: usize = 4_096;

#[doc = "Provider source naming the assertions and support records a connection's policy contributes."]
pub(crate) fn policy_source(connection: ConnectionId) -> String {
    format!("clams-policy:{connection}")
}

#[doc = "Wallet source naming the ownership assertions of a connection's policy."]
pub(crate) fn policy_wallet_source(connection: ConnectionId) -> String {
    format!("clams-policy-wallet:{connection}")
}

#[doc = "Checks that every part of `policy` is well formed for `connection`; the message says which part is not."]
pub(crate) fn validate(
    connection: ConnectionId,
    policy: &BitcoinWalletPolicy,
) -> Result<(), String> {
    validate_counts(policy)?;
    validate_identities(policy)?;
    for (txid, allocation) in &policy.allocations {
        validate_txid(txid)?;
        for outpoint in allocation.prevouts.keys() {
            let parsed: bitcoin::OutPoint = outpoint.parse().map_err(|error| {
                format!("Bitcoin allocation previous output `{outpoint}` is invalid: {error}")
            })?;
            if parsed.to_string() != *outpoint {
                return Err(format!(
                    "Bitcoin allocation previous output `{outpoint}` must use canonical txid:vout"
                ));
            }
        }
        clams_core::bitcoin::policy_allocation(
            allocation,
            txid.parse().map_err(|error| {
                format!("Bitcoin allocation transaction id is invalid: {error}")
            })?,
        )
        .map_err(|error| format!("Bitcoin allocation is invalid: {error}"))?;
    }
    if let Some(funding) = &policy.funding {
        validate_funding_application(funding, FundingApplicationLimits::default())
            .map_err(|error| format!("Bitcoin policy funding is invalid: {error}"))?;
    }
    closing::validate(&policy_source(connection), policy.closing.as_ref())
}

fn validate_counts(policy: &BitcoinWalletPolicy) -> Result<(), String> {
    let candidates = policy.spend_sets.iter().try_fold(0_usize, |count, set| {
        count.checked_add(set.candidates.len())
    });
    let total = policy
        .ownership
        .len()
        .checked_add(policy.purposes.len())
        .and_then(|count| count.checked_add(policy.spend_sets.len()));
    if total.is_none_or(|count| count > MAX_ASSERTIONS)
        || candidates.is_none_or(|count| count > MAX_ASSERTIONS)
    {
        return Err(format!(
            "Bitcoin policy has more than {MAX_ASSERTIONS} assertions; split the wallet or remove assertions"
        ));
    }
    Ok(())
}

fn validate_identities(policy: &BitcoinWalletPolicy) -> Result<(), String> {
    for assertion in &policy.ownership {
        if let clams_bitcoin::archive::ArchiveOwnershipTarget::OutPoint(outpoint) =
            &assertion.target
        {
            validate_outpoint(outpoint)?;
        }
    }
    for assertion in &policy.purposes {
        validate_txid(&assertion.txid)?;
        if let clams_bitcoin::archive::ArchivePurposeTarget::Input(outpoint) = &assertion.target {
            validate_outpoint(outpoint)?;
        }
    }
    for set in &policy.spend_sets {
        validate_outpoint(&set.outpoint)?;
        for candidate in &set.candidates {
            validate_txid(&candidate.txid)?;
        }
    }
    Ok(())
}

fn validate_outpoint(outpoint: &ArchiveOutPoint) -> Result<(), String> {
    validate_txid(&outpoint.txid)
}

fn validate_txid(value: &str) -> Result<(), String> {
    match value.parse::<bitcoin::Txid>() {
        Ok(txid) if txid.to_string() == value => Ok(()),
        _ => Err(format!(
            "Bitcoin policy transaction id `{value}` is not a canonical lowercase txid"
        )),
    }
}

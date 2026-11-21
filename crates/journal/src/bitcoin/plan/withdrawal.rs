#![doc = "Wallet withdrawals and their identified miner fee at the node-reported spend time."]
use super::{
    AccountRole, ActivityKind, AssetId, ConnectionId, EntrySide, JournalId, JournalPlan, PlanError,
    posting,
};
use crate::BitcoinActivityKind;
use bitcoin::{Network, Txid};
use clams_ledger::{Amount, DateTime, Utc};

#[doc = "Posts the confirmed net wallet withdrawal. Only the explicitly allocated miner fee is posted as a fee."]
#[doc = "# Errors"]
#[doc = "Rejects invalid journal identities and a fee greater than the withdrawn amount."]
pub fn plan_node_wallet_withdrawal(
    network: Network,
    txid: Txid,
    wallet: ConnectionId,
    asset: AssetId,
    timestamp: DateTime<Utc>,
    withdrawn_sats: u64,
    (payment, fee_sats): (u64, Option<u64>),
) -> Result<JournalPlan, PlanError> {
    let activity = BitcoinActivityKind::Send;
    let residual = withdrawn_sats
        .checked_sub(payment)
        .ok_or(PlanError::AmountOverflow {
            calculation: "node wallet payment",
        })?;
    let (suffix, residual_role) = match fee_sats {
        Some(fee) if fee == residual => ("fee", AccountRole::Fee),
        Some(_) => {
            return Err(PlanError::AmountOverflow {
                calculation: "node wallet fee allocation",
            });
        }
        None => ("unallocated", AccountRole::Counterparty),
    };
    let mut postings = Vec::new();
    for (suffix, side, value, role) in [
        (
            "wallet",
            EntrySide::Credit,
            withdrawn_sats,
            AccountRole::WalletAsset,
        ),
        (
            "counterparty",
            EntrySide::Debit,
            payment,
            AccountRole::Counterparty,
        ),
        (suffix, EntrySide::Debit, residual, residual_role),
    ] {
        if value > 0 {
            postings.push(posting(
                format!("node-wallet-spend:{wallet}:{suffix}"),
                wallet,
                asset,
                side,
                Amount::from_sats(value),
                role,
                activity,
            )?);
        }
    }
    let id = JournalId::new(&format!("bitcoin:{network}:{txid}"))
        .map_err(|source| PlanError::JournalId { source })?;
    Ok(JournalPlan::new(
        id,
        timestamp,
        ActivityKind::Bitcoin(activity),
        postings,
    ))
}

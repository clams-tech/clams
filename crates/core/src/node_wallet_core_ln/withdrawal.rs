#![doc = "Ordinary CLN wallet payments attested by withdrawals, change and external deposits."]
use super::{prepare::timestamp, types::CoreLnLifecycleError};
use bitcoin::{Network, OutPoint, Transaction, Txid};
use clams_journal::{JournalPlan, bitcoin::plan_node_wallet_withdrawal};
use clams_ledger::{AssetId, ConnectionId};
use clams_source::movements::{MovementAccount, NativeMovementRecord};
use std::collections::BTreeMap;

#[doc = "Plans a net wallet spend from the node's movements. CLN can announce the external output at height zero before its confirmed wallet spend. With raw bytes every input and output must be explained. A movement-only payment books the wallet outflow with unallocated costs."]
#[doc = "# Errors"]
#[doc = "Returns an error for unrepresentable timestamps, amounts or identifiers."]
pub fn wallet_withdrawal(
    network: Network,
    node: ConnectionId,
    asset: AssetId,
    txid: Txid,
    transaction: Option<&Transaction>,
    moves: &[NativeMovementRecord],
    tip: u32,
) -> Result<Option<(JournalPlan, u64)>, CoreLnLifecycleError> {
    let mut inputs = BTreeMap::new();
    let mut outputs = BTreeMap::new();
    let mut first = None;
    for record in moves {
        let Some(chain) = record.chain() else {
            continue;
        };
        let point = chain.utxo();
        let sender = chain.spending_txid();
        if sender.unwrap_or(point.txid) != txid {
            continue;
        }
        let (entries, value, owned) = match (sender, record.account(), record.primary_tag()) {
            (Some(_), MovementAccount::Wallet, "withdrawal") => {
                first = first.or(Some(record));
                (&mut inputs, record.debit_msat(), true)
            }
            (None, MovementAccount::Wallet, "deposit") if chain.originating_account().is_none() => {
                (&mut outputs, record.credit_msat(), true)
            }
            (None, MovementAccount::External, "deposit")
                if chain.originating_account() == Some(&MovementAccount::Wallet) =>
            {
                (&mut outputs, record.credit_msat(), false)
            }
            _ => return Ok(None),
        };
        let included_heights = if owned { 1..=tip } else { 0..=tip };
        if !included_heights.contains(&chain.blockheight())
            || !value.is_multiple_of(1000)
            || entries.insert(point, (value / 1000, owned)).is_some()
        {
            return Ok(None);
        }
    }
    let Some(first) = first else {
        return Ok(None);
    };
    if !outputs.values().any(|(_, owned)| !owned) {
        return Ok(None);
    }
    if transaction.is_some_and(|tx| !covers_transaction(tx, txid, &inputs, &outputs)) {
        return Ok(None);
    }
    let input = sum(inputs.values().map(|(value, _)| *value))?;
    let change = sum(outputs
        .values()
        .filter(|(_, own)| *own)
        .map(|(value, _)| *value))?;
    let external = sum(outputs
        .values()
        .filter(|(_, own)| !*own)
        .map(|(value, _)| *value))?;
    let Some(net) = input.checked_sub(change) else {
        return Ok(None);
    };
    let Some(residual) = net.checked_sub(external) else {
        return Ok(None);
    };
    let fee = transaction.map(|_| residual);
    let unallocated = if fee.is_some() { 0 } else { residual };
    plan_node_wallet_withdrawal(
        network,
        txid,
        node,
        asset,
        timestamp(first)?,
        net,
        (external, fee),
    )
    .map(|plan| Some((plan, unallocated)))
    .map_err(|error| CoreLnLifecycleError::Plan(error.to_string()))
}

fn sum(mut amounts: impl Iterator<Item = u64>) -> Result<u64, CoreLnLifecycleError> {
    amounts
        .try_fold(0_u64, u64::checked_add)
        .ok_or(CoreLnLifecycleError::AmountOverflow)
}

fn covers_transaction(
    tx: &Transaction,
    txid: Txid,
    inputs: &BTreeMap<OutPoint, (u64, bool)>,
    outputs: &BTreeMap<OutPoint, (u64, bool)>,
) -> bool {
    tx.input.len() == inputs.len()
        && tx.output.len() == outputs.len()
        && tx
            .input
            .iter()
            .all(|input| inputs.contains_key(&input.previous_output))
        && (0_u32..)
            .zip(&tx.output)
            .all(|(vout, _)| outputs.contains_key(&OutPoint::new(txid, vout)))
}

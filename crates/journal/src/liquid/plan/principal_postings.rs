#![doc = "Principal postings for allocated Liquid receipts and sender outputs."]
use super::{
    AccountRole, AssetId, BTreeMap, BTreeSet, ConnectionId, EntrySide, LiquidAllocation,
    LiquidAssetId, LiquidError, LiquidOwnership, LiquidPlanningFacts, OutputValue, PostingIntent,
    post,
};

pub(super) fn append_allocated_principal(
    allocation: &LiquidAllocation,
    local_wallets: &BTreeSet<ConnectionId>,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
    postings: &mut Vec<PostingIntent>,
) -> Result<(), LiquidError> {
    for counterparty in &allocation.counterparties {
        if !local_wallets.contains(&counterparty.wallet) {
            return Err(LiquidError::Invalid(
                "counterparty allocation refers to a non-participating wallet",
            ));
        }
        postings.push(post(
            &format!("allocation:{}", counterparty.id),
            counterparty.wallet,
            OutputValue {
                asset: counterparty.asset,
                atoms: counterparty.atoms,
            },
            counterparty.side,
            AccountRole::Counterparty,
            bindings,
            match counterparty.side {
                EntrySide::Debit => super::super::activity::LiquidActivity::Send,
                EntrySide::Credit => super::super::activity::LiquidActivity::Receive,
            },
        )?);
    }
    for transfer in &allocation.transfers {
        if !local_wallets.contains(&transfer.from) || !local_wallets.contains(&transfer.to) {
            return Err(LiquidError::Invalid(
                "internal transfer allocation refers to a non-participating wallet",
            ));
        }
        let value = OutputValue {
            asset: transfer.asset,
            atoms: transfer.atoms,
        };
        postings.push(post(
            &format!("transfer:{}:source", transfer.id),
            transfer.from,
            value,
            EntrySide::Debit,
            AccountRole::InternalTransfer,
            bindings,
            super::super::activity::LiquidActivity::Transfer,
        )?);
        postings.push(post(
            &format!("transfer:{}:destination", transfer.id),
            transfer.to,
            value,
            EntrySide::Credit,
            AccountRole::InternalTransfer,
            bindings,
            super::super::activity::LiquidActivity::Transfer,
        )?);
    }
    Ok(())
}
pub(super) fn append_receipts(
    transaction: &LiquidPlanningFacts,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
    postings: &mut Vec<PostingIntent>,
) -> Result<(), LiquidError> {
    let activity = if transaction.inputs.iter().any(|input| input.pegin) {
        super::super::activity::LiquidActivity::Send
    } else {
        super::super::activity::LiquidActivity::Receive
    };
    for output in &transaction.outputs {
        let (LiquidOwnership::Owned(owner), Some(value)) = (output.ownership, output.value) else {
            continue;
        };
        if !output.fee && !output.burn && !output.pegout && value.atoms > 0 {
            postings.push(post(
                &format!("output:{}:counterparty", output.vout),
                owner,
                value,
                EntrySide::Credit,
                AccountRole::Counterparty,
                bindings,
                activity,
            )?);
        }
    }
    Ok(())
}
pub(super) fn append_external_outputs(
    transaction: &LiquidPlanningFacts,
    sender: ConnectionId,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
    postings: &mut Vec<PostingIntent>,
) -> Result<(), LiquidError> {
    for output in &transaction.outputs {
        if output.fee || output.burn {
            continue;
        }
        if output.ownership == LiquidOwnership::External
            && let Some(value) = output.value
            && value.atoms > 0
        {
            postings.push(post(
                &format!("output:{}:counterparty", output.vout),
                sender,
                value,
                EntrySide::Debit,
                AccountRole::Counterparty,
                bindings,
                if output.pegout {
                    super::super::activity::LiquidActivity::Receive
                } else {
                    super::super::activity::LiquidActivity::Send
                },
            )?);
        }
    }
    Ok(())
}

pub(super) fn append_owned_transfers(
    transaction: &LiquidPlanningFacts,
    sender: ConnectionId,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
    postings: &mut Vec<PostingIntent>,
) -> Result<(), LiquidError> {
    for output in &transaction.outputs {
        if output.fee || output.burn || output.pegout {
            continue;
        }
        if let (LiquidOwnership::Owned(recipient), Some(value)) = (output.ownership, output.value)
            && recipient != sender
            && value.atoms > 0
        {
            postings.push(post(
                &format!("output:{}:transfer:source", output.vout),
                sender,
                value,
                EntrySide::Debit,
                AccountRole::InternalTransfer,
                bindings,
                super::super::activity::LiquidActivity::Transfer,
            )?);
            postings.push(post(
                &format!("output:{}:transfer:destination", output.vout),
                recipient,
                value,
                EntrySide::Credit,
                AccountRole::InternalTransfer,
                bindings,
                super::super::activity::LiquidActivity::Transfer,
            )?);
        }
    }
    Ok(())
}

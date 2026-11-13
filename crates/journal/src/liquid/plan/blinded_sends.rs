#![doc = "Values blinded external outputs of a wholly owned and opened transaction by conservation."]
use super::{
    AssetId, BTreeMap, ConnectionId, EntrySide, LiquidAssetId, LiquidError, LiquidOwnership,
    LiquidPlanningFacts, OutputValue, PostingIntent, post,
};
use crate::AccountRole;

#[doc = r" Books the value left after owned inputs, known outputs and fee as one unknown send per asset."]
pub(super) fn append_blinded_sends(
    transaction: &LiquidPlanningFacts,
    sender: ConnectionId,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
    postings: &mut Vec<PostingIntent>,
) -> Result<(), LiquidError> {
    if !transaction.outputs.iter().any(is_blinded_external) {
        return Ok(());
    }
    let mut booked = false;
    for (asset, atoms) in unaccounted(transaction)? {
        if atoms < 0 {
            return Err(LiquidError::Unconserved {
                txid: transaction.txid,
            });
        }
        let Ok(atoms) = u64::try_from(atoms) else {
            return Err(LiquidError::Invalid("unaccounted value exceeds 64 bits"));
        };
        if atoms > 0 {
            postings.push(post(
                &format!("blinded:{asset}:counterparty"),
                sender,
                OutputValue { asset, atoms },
                EntrySide::Debit,
                AccountRole::Counterparty,
                bindings,
                super::super::activity::LiquidActivity::Send,
            )?);
            booked = true;
        }
    }
    if booked {
        Ok(())
    } else {
        Err(LiquidError::Unconserved {
            txid: transaction.txid,
        })
    }
}

fn is_blinded_external(output: &super::super::LiquidPlanningOutput) -> bool {
    !output.fee
        && !output.burn
        && !output.pegout
        && output.ownership == LiquidOwnership::External
        && output.value.is_none()
}

fn unaccounted(
    transaction: &LiquidPlanningFacts,
) -> Result<BTreeMap<LiquidAssetId, i128>, LiquidError> {
    let mut totals = BTreeMap::new();
    for input in &transaction.inputs {
        if !input.pegin && !matches!(input.ownership, LiquidOwnership::Owned(_)) {
            continue;
        }
        for value in input.value.iter().chain(input.issued.iter().flatten()) {
            adjust(&mut totals, *value, i128::checked_add)?;
        }
    }
    for value in transaction.outputs.iter().filter_map(|output| output.value) {
        adjust(&mut totals, value, i128::checked_sub)?;
    }
    Ok(totals)
}

fn adjust(
    totals: &mut BTreeMap<LiquidAssetId, i128>,
    value: OutputValue,
    operation: fn(i128, i128) -> Option<i128>,
) -> Result<(), LiquidError> {
    let total = totals.entry(value.asset).or_insert(0);
    *total = operation(*total, i128::from(value.atoms)).ok_or(LiquidError::Invalid(
        "Liquid conservation arithmetic overflow",
    ))?;
    Ok(())
}

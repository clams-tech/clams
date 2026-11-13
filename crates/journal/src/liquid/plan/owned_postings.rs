#![doc = "Postings for owned Liquid inputs and outputs."]
use super::{
    AccountRole, AssetId, BTreeMap, EntrySide, LiquidAssetId, LiquidError, LiquidOwnership,
    LiquidPlanningFacts, PostingIntent, post,
};

pub(super) fn append_owned(
    transaction: &LiquidPlanningFacts,
    bindings: &BTreeMap<LiquidAssetId, AssetId>,
    activity: super::super::activity::LiquidActivity,
    postings: &mut Vec<PostingIntent>,
) -> Result<(), LiquidError> {
    for input in &transaction.inputs {
        let LiquidOwnership::Owned(owner) = input.ownership else {
            continue;
        };
        let value = input
            .value
            .ok_or(LiquidError::Invalid("owned input lost its opening"))?;
        if value.atoms > 0 {
            postings.push(post(
                &format!("input:{}:asset", input.outpoint),
                owner,
                value,
                EntrySide::Credit,
                AccountRole::LiquidAsset,
                bindings,
                activity,
            )?);
        }
        for (issuance_index, issued) in input.issued.iter().enumerate() {
            let issued = issued.ok_or(LiquidError::Invalid("owned issuance lost its opening"))?;
            if issued.atoms == 0 {
                continue;
            }
            postings.push(post(
                &format!("issuance:{}:{issuance_index}:counterparty", input.outpoint),
                owner,
                issued,
                EntrySide::Credit,
                AccountRole::Counterparty,
                bindings,
                super::super::activity::LiquidActivity::Issuance,
            )?);
        }
    }

    for output in &transaction.outputs {
        if output.fee || output.burn || output.pegout {
            continue;
        }
        if let LiquidOwnership::Owned(owner) = output.ownership {
            let value = output
                .value
                .ok_or(LiquidError::Invalid("owned output lost its opening"))?;
            if value.atoms > 0 {
                postings.push(post(
                    &format!("output:{}:asset", output.vout),
                    owner,
                    value,
                    EntrySide::Debit,
                    AccountRole::LiquidAsset,
                    bindings,
                    activity,
                )?);
            }
        }
    }

    Ok(())
}

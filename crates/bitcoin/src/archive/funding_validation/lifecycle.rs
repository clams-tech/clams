#![doc = r" Validation of the funding lifecycle in archive inputs."]
use super::{
    FundingApplicationError, FundingApplicationInput, FundingApplicationLimits, check_identity,
    check_payload_budget,
};
use std::str::FromStr;
pub(super) fn validate(
    value: &FundingApplicationInput,
    limits: FundingApplicationLimits,
    nested: &mut usize,
) -> Result<(), FundingApplicationError> {
    if value.claims.len() > 128 {
        return Err(FundingApplicationError::Bound("claim count"));
    }
    if let Some(selection) = &value.active_spend {
        check_payload_budget(&selection.payload, limits, nested)?;
        super::super::active_spend::active_spend(selection, &value.txid)
            .map_err(FundingApplicationError::ActiveSpend)?;
    }
    let mut claim_inputs = std::collections::BTreeSet::new();
    for claim in &value.claims {
        check_identity(&claim.commitment_application)?;
        bitcoin::Txid::from_str(&claim.commitment_txid)
            .map_err(FundingApplicationError::hash("claim parent"))?;
        if !claim_inputs.insert(claim.input_index) {
            return Err(FundingApplicationError::Conflict("duplicate claim input"));
        }
    }
    Ok(())
}

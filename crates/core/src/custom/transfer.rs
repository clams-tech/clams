#![doc = "Composition of custom-source transfers."]
use super::{
    CustomCompositionReview as Review, CustomRowComposition, CustomStatementContext, review,
    timestamp,
};
use clams_journal::transfer::{
    ManagedTransferEndpoint, ManagedTransferEndpointInput, TransferDirection, TransferFee,
};
use clams_source::custom::CustomTransfer;

pub(super) fn compose(
    value: &CustomTransfer,
    direction: TransferDirection,
    source_id: &str,
    context: &CustomStatementContext,
    revision: u64,
) -> Result<CustomRowComposition, super::CustomCompositionError> {
    if direction == TransferDirection::Deposit && value.fee_msat > 0 {
        return Ok(review(Review::DepositFee));
    }
    if value.principal_msat == 0 || !valid_movement(value, direction) {
        return Ok(review(Review::ContradictoryAmounts));
    }
    let Some(settled_at) = timestamp(value.timestamp) else {
        return Ok(review(Review::InvalidTimestamp));
    };
    let endpoint = ManagedTransferEndpoint::try_from(ManagedTransferEndpointInput {
        source_id: source_id.to_owned(),
        wallet_id: context.owned_connection.to_string(),
        asset_id: context.bitcoin_asset.to_string(),
        revision,
        network: context.network.to_string(),
        settled_at: settled_at.to_rfc3339(),
        direction,
        principal_msat: value.principal_msat,
        fees: if value.fee_msat == 0 {
            Vec::new()
        } else {
            vec![TransferFee {
                id: "btc-fee".into(),
                amount_msat: value.fee_msat,
            }]
        },
    })?;
    Ok(CustomRowComposition::Endpoint(endpoint))
}

const fn valid_movement(value: &CustomTransfer, direction: TransferDirection) -> bool {
    match direction {
        TransferDirection::Deposit => value.principal_msat.checked_sub(value.fee_msat).is_some(),
        TransferDirection::Withdrawal => value.principal_msat.checked_add(value.fee_msat).is_some(),
    }
}

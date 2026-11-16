#![doc = "Validated managed and Lightning source movement endpoints."]

mod any_endpoint;
mod endpoint;
mod lightning;
pub mod managed_balance;
mod movement;
pub use any_endpoint::TransferEndpoint;
pub use lightning::{
    LightningAssetLocationInput, LightningCorrelationInput, LightningHtlcPartInput,
    LightningInternalRoutingFeeInput, LightningMovementFeeInput, LightningMovementInput,
    LightningPaymentAttemptAmountsInput, LightningSettlementRailInput, LightningTransferEndpoint,
    LightningTransferEndpointInput, LightningTransferSourceInput, MAX_LIGHTNING_TRANSFER_ITEMS,
};
pub use movement::{ManagedMovement, ManagedMovementInput, ManagedMovementKind};
mod error;

pub use endpoint::{
    MAX_TRANSFER_ID_BYTES, ManagedTransferEndpoint, ManagedTransferEndpointInput,
    TransferDirection, TransferFee,
};
pub use error::ManagedTransferError;

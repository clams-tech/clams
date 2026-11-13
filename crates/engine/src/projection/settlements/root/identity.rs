#![doc = "Invoice and payment identities of root settlement records."]

use crate::projection::ProjectionError;
use clams_journal::lightning::{InvoiceId, PaymentId, UnresolvedEndpointIdentity};
use clams_ledger::ConnectionId;

pub(super) fn invoice_identity(
    wallet: ConnectionId,
    source_id: &str,
) -> Result<UnresolvedEndpointIdentity, ProjectionError> {
    let id = InvoiceId::new(source_id).map_err(ProjectionError::invalid_because(
        "invalid unresolved NWC source identity",
    ))?;
    Ok(UnresolvedEndpointIdentity::Invoice { wallet, id })
}

pub(super) fn payment_identity(
    wallet: ConnectionId,
    transaction_id: &str,
) -> Result<UnresolvedEndpointIdentity, ProjectionError> {
    let id = PaymentId::new(transaction_id).map_err(ProjectionError::invalid_because(
        "invalid unresolved NWC source identity",
    ))?;
    Ok(UnresolvedEndpointIdentity::Payment { wallet, id })
}

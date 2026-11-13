#![doc = r" Bounds checks on an LND checkpoint before it is written."]

use crate::api::StorageError;

use super::{
    chain_checkpoint::MAX_CHECKPOINT_ITEMS,
    limits::check_bound,
    lnd_checkpoint::LndCheckpoint,
    lnd_records::{
        LndForward, LndInvoice, LndPayment, LndRecordBytes, MAX_LND_PROVIDER_ID_BYTES,
        MAX_LND_RECORD_BYTES,
    },
};

#[doc = "Validates the record bounds of `checkpoint`; the chain part is validated by the chain writer."]
pub(super) fn validate(checkpoint: &LndCheckpoint) -> Result<(), StorageError> {
    check_bound(
        "checkpoint invoices",
        MAX_CHECKPOINT_ITEMS,
        checkpoint.invoices.len(),
    )?;
    check_bound(
        "checkpoint payments",
        MAX_CHECKPOINT_ITEMS,
        checkpoint.payments.len(),
    )?;
    check_bound(
        "checkpoint forwards",
        MAX_CHECKPOINT_ITEMS,
        checkpoint.forwards.len(),
    )?;
    check_bound(
        "checkpoint outputs",
        MAX_CHECKPOINT_ITEMS,
        checkpoint.outputs.len(),
    )?;
    check_bound(
        "checkpoint inputs",
        MAX_CHECKPOINT_ITEMS,
        checkpoint.inputs.len(),
    )?;
    check_bound(
        "checkpoint wallet rows",
        MAX_CHECKPOINT_ITEMS,
        checkpoint.wallet.len(),
    )?;
    if let Some(snapshot) = &checkpoint.channels {
        check_bound(
            "checkpoint channels",
            MAX_CHECKPOINT_ITEMS,
            snapshot.channels.len(),
        )?;
        for channel in &snapshot.channels {
            check_row(&channel.provider_id, &channel.record)?;
        }
    }
    validate_rows(
        &checkpoint.invoices,
        &checkpoint.payments,
        &checkpoint.forwards,
    )
}

#[doc = "Validates the identity and byte bounds of every record."]
pub(super) fn validate_rows(
    invoices: &[LndInvoice],
    payments: &[LndPayment],
    forwards: &[LndForward],
) -> Result<(), StorageError> {
    for invoice in invoices {
        check_row(&invoice.provider_id, &invoice.record)?;
    }
    for payment in payments {
        check_row(&payment.provider_id, &payment.record)?;
    }
    for forward in forwards {
        check_row(&forward.provider_id, &forward.record)?;
    }
    Ok(())
}

pub(super) fn check_row(provider_id: &[u8], record: &LndRecordBytes) -> Result<(), StorageError> {
    if provider_id.is_empty() {
        return Err(StorageError::InvalidInput(
            "LND provider id must not be empty".to_owned(),
        ));
    }
    check_bound(
        "LND provider id bytes",
        MAX_LND_PROVIDER_ID_BYTES,
        provider_id.len(),
    )?;
    if record.bytes.is_empty() {
        return Err(StorageError::InvalidInput(
            "LND record bytes must not be empty".to_owned(),
        ));
    }
    check_bound("LND record bytes", MAX_LND_RECORD_BYTES, record.bytes.len())
}

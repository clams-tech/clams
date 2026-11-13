#![doc = "Safe sync status of a connection, read from its archive."]

use super::{LndConnectionError, LndSyncStatus, ValidatedLndState};
use crate::EngineRead;

pub(super) fn status(
    read: &EngineRead<'_>,
    state: &ValidatedLndState,
) -> Result<LndSyncStatus, LndConnectionError> {
    let resume = read.engine().store.read_lnd_resume(state.connection.id)?;
    let positive = |value: u64| (value > 0).then_some(value);
    Ok(LndSyncStatus {
        profile: state.settings.profile,
        connection_generation: state.connection.generation,
        configuration_revision: state.configuration.revision,
        data_revision: read.view().connection_data_revision(state.connection.id)?,
        last_sync: resume.completed_at.and_then(|seconds| {
            clams_source::Timestamp::new(i64::try_from(seconds).unwrap_or_default(), 0)
                .into_iter()
                .next()
        }),
        invoice_offset: positive(resume.invoices.add_index),
        payment_offset: positive(resume.payments.index_offset),
        forward_cursor: clams_source::lnd_rest::ForwardPageCursor::new(
            resume.forwards.last_timestamp_ns,
            resume.forwards.offset_in_second,
        )
        .into_iter()
        .find(|cursor| cursor.last_timestamp_ns() > 0),
    })
}

#![doc = "Safe sync status of a connection, read from its archive."]

use super::{CoreLnConnectionError, CoreLnSyncStatus, ValidatedCoreLnState};
use crate::EngineRead;

pub(super) fn status(
    read: &EngineRead<'_>,
    state: &ValidatedCoreLnState,
) -> Result<CoreLnSyncStatus, CoreLnConnectionError> {
    let resume = read.engine().store.read_cln_resume(state.connection.id)?;
    let data_revision = read.view().connection_data_revision(state.connection.id)?;
    let positive = |value: u64| (value > 0).then_some(value);
    Ok(CoreLnSyncStatus {
        sync_profile: state.settings.sync_profile,
        connection_generation: state.connection.generation,
        configuration_revision: state.configuration.revision,
        data_revision,
        last_sync: resume.completed_at.and_then(|seconds| {
            clams_source::Timestamp::new(i64::try_from(seconds).unwrap_or_default(), 0)
                .into_iter()
                .next()
        }),
        channel_movement_cursor: positive(resume.channel_moves),
        chain_movement_cursor: positive(resume.chain_moves),
        invoice_cursor: positive(resume.invoices),
        forward_cursor: positive(resume.forwards),
        payment_cursor: positive(resume.payments),
    })
}

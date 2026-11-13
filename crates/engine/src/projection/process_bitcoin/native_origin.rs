#![doc = "Where an LND connection's completed archive run is read from, and the cap on wallet output claims per LND transaction."]

use super::{Engine, ProjectionError, SourceVersion};

#[doc = r" Most wallet output claims one LND transaction may carry into archive."]
pub(super) const MAX_OUTPUT_CLAIMS_PER_TRANSACTION: usize = 1000;

pub(super) struct NativeOrigin {
    pub(super) label: String,
    pub(super) snapshot_record: String,
    pub(super) source_version: SourceVersion,
    pub(super) archive: crate::connections::lnd::archive::ArchiveInput,
}

pub(super) fn native_origin(
    engine: &Engine,
    state: &crate::connections::lnd::ValidatedLndState,
) -> Result<Option<NativeOrigin>, ProjectionError> {
    let resume = engine
        .store
        .read_lnd_resume(state.connection.id)
        .map_err(ProjectionError::SourceStorage)?;
    if resume.completed_at.is_none() {
        return Ok(None);
    }
    let data_revision = engine
        .read()
        .map_err(ProjectionError::SourceStorage)?
        .view()
        .connection_data_revision(state.connection.id)
        .map_err(ProjectionError::SourceStorage)?;
    Ok(Some(NativeOrigin {
        label: "archive".to_owned(),
        snapshot_record: clams_storage_sqlite::api::archive::archive_run_id(
            &state.connection.id.to_string(),
            data_revision,
        ),
        source_version: state.settings.transport.source_version(),
        archive: crate::connections::lnd::archive::ArchiveInput {
            settings: state.settings.clone(),
        },
    }))
}

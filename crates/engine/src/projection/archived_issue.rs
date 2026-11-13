#![doc = "Retained detail and source authority of issues raised for archived Lightning records."]

use super::issue_detail::{ArchivedIssueAuthority, ArchivedLightningIssue};
use super::{ArchivedJournalIssue, ProjectionError};
use crate::connections::archived_record::ArchivedRecord;

#[doc = r" Retained detail of `outcome`, under its own source authority or else `authority`."]
pub(super) fn archived_issue_detail(
    authority: &ArchivedIssueAuthority,
    outcome: &ArchivedJournalIssue,
) -> Result<Vec<u8>, ProjectionError> {
    let authority = outcome.source_authority.as_ref().map_or_else(
        || Ok(authority.clone()),
        |binding| {
            serde_json::from_str(binding)
                .map(ArchivedIssueAuthority::Connection)
                .map_err(ProjectionError::from)
        },
    )?;
    let payload = ArchivedLightningIssue {
        authority,
        outcome: outcome.clone(),
    };
    serde_json::to_vec(&payload).map_err(ProjectionError::from)
}

pub(super) fn source_authority(record: &ArchivedRecord) -> Result<Option<String>, ProjectionError> {
    source_authority_record(record)?
        .map(|record| serde_json::to_string(&record))
        .transpose()
        .map_err(ProjectionError::from)
}

pub(super) fn source_authority_record(
    record: &ArchivedRecord,
) -> Result<Option<super::archived_model::ArchivedSourceIssueAuthority>, ProjectionError> {
    if record.attribution() != clams_source::AttributionRole::Owned {
        return Ok(None);
    }
    let scope = clams_storage_sqlite::api::IngestSourceScope::try_new(
        &record.source_version,
        record.network,
        &record.participant,
    )
    .map_err(ProjectionError::SourceStorage)?;
    Ok(Some(super::archived_model::ArchivedSourceIssueAuthority {
        connection_id: record.connection_id.to_string(),
        dataset: serde_json::to_string(&record.dataset)?,
        source_scope: serde_json::to_string(&scope)?,
        normalization_version: serde_json::to_string(&record.normalization_version)?,
    }))
}

#[doc = r" Failed projection for `record`; an unavailable source authority is reported beside `detail`."]
pub(super) fn failed_observation(
    record: &ArchivedRecord,
    observation_id: String,
    detail: String,
) -> super::ArchivedLightningProjection {
    match source_authority(record) {
        Ok(authority) => {
            super::settlements::failed_projection(None, observation_id, detail, authority)
        }
        Err(error) => super::settlements::failed_projection(
            None,
            observation_id,
            format!("{detail}; source authority unavailable: {error}"),
            None,
        ),
    }
}

#[doc = r" Source authority for an infallible lightning projection; a failure becomes its failed projection."]
pub(super) fn source_authority_or_failure(
    record: &ArchivedRecord,
    observation_id: &str,
) -> Result<Option<String>, super::ArchivedLightningProjection> {
    source_authority(record).map_err(|error| {
        super::settlements::failed_projection(
            None,
            observation_id.to_owned(),
            error.to_string(),
            None,
        )
    })
}

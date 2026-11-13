#![doc = r" Presentation of archived Lightning issues."]

use clams_engine::issue_detail::{ArchivedIssueAuthority, ArchivedLightningIssue};

use super::presented::{Presented, serde_name};
use crate::storage::CliResult;

pub(super) fn archived(detail: &ArchivedLightningIssue) -> CliResult<Presented> {
    let outcome = &detail.outcome;
    let presented = Presented::tagged("archived_lightning", detail)?
        .field("Observation", &outcome.observation_id)
        .field("Outcome", serde_name(&outcome.kind)?);
    Ok(match &detail.authority {
        ArchivedIssueAuthority::Root => presented.field("Processing authority", "root"),
        ArchivedIssueAuthority::Connection(authority) => presented
            .field("Processing authority", "connection")
            .field("Connection", &authority.connection_id)
            .field("Dataset", &authority.dataset)
            .field("Source scope", &authority.source_scope)
            .field("Normalization version", &authority.normalization_version),
    })
}

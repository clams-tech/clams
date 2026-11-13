#![doc = "Maps Lightning planning outcomes to journals or issues carrying the same source event origin."]

use super::{
    ArchivedJournalIssue, ArchivedJournalIssueKind, ArchivedLightningProjection,
    LightningJournalizeOutcome,
};

pub(in crate::projection) fn collect_lightning_outcomes(
    observation_id: &str,
    origin: &clams_journal::JournalOrigin,
    outcomes: Vec<LightningJournalizeOutcome>,
    source_authority: Option<&String>,
) -> ArchivedLightningProjection {
    let mut journals = Vec::new();
    let mut issues = Vec::new();
    for outcome in outcomes {
        match outcome {
            LightningJournalizeOutcome::Posted { activity, .. } => {
                journals.push(activity.into_envelope(origin.clone()));
            }
            LightningJournalizeOutcome::NeedsReview { reason, .. } => {
                issues.push(ArchivedJournalIssue {
                    event_id: Some(origin.canonical_entity_id().to_owned()),
                    observation_id: observation_id.to_owned(),
                    kind: ArchivedJournalIssueKind::NeedsReview,
                    detail: crate::projection::lightning_reason::review_reason_text(&reason),
                    source_authority: source_authority.cloned(),
                });
            }
            LightningJournalizeOutcome::Skipped { reason, .. } => {
                issues.push(ArchivedJournalIssue {
                    event_id: Some(origin.canonical_entity_id().to_owned()),
                    observation_id: observation_id.to_owned(),
                    kind: ArchivedJournalIssueKind::Skipped,
                    detail: crate::projection::lightning_reason::skip_reason_text(&reason),
                    source_authority: source_authority.cloned(),
                });
            }
            LightningJournalizeOutcome::Failed { error, .. } => {
                issues.push(ArchivedJournalIssue {
                    event_id: Some(origin.canonical_entity_id().to_owned()),
                    observation_id: observation_id.to_owned(),
                    kind: ArchivedJournalIssueKind::Failed,
                    detail: error.to_string(),
                    source_authority: source_authority.cloned(),
                });
            }
        }
    }
    ArchivedLightningProjection { journals, issues }
}

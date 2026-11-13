#![doc = "Settlement projection: NWC records and root correlation groups."]

use super::{
    ArchivedJournalIssue, ArchivedJournalIssueKind, ArchivedLightningProjection,
    ArchivedSettlementFact, ArchivedSettlementRecord, ArchivedSettlementRole,
};

mod nwc;
mod nwc_issue_text;
pub(super) mod root;

pub(super) fn review_projection(
    event_id: Option<String>,
    observation_id: String,
    detail: String,
    source_authority: Option<String>,
) -> ArchivedLightningProjection {
    ArchivedLightningProjection {
        journals: Vec::new(),
        issues: vec![ArchivedJournalIssue {
            event_id,
            observation_id,
            kind: ArchivedJournalIssueKind::NeedsReview,
            detail,
            source_authority,
        }],
    }
}

pub(super) fn failed_projection(
    event_id: Option<String>,
    observation_id: String,
    detail: String,
    source_authority: Option<String>,
) -> ArchivedLightningProjection {
    ArchivedLightningProjection {
        journals: Vec::new(),
        issues: vec![ArchivedJournalIssue {
            event_id,
            observation_id,
            kind: ArchivedJournalIssueKind::Failed,
            detail,
            source_authority,
        }],
    }
}

pub(super) fn failed_settlement_issue(
    record: &ArchivedSettlementRecord,
    detail: String,
) -> ArchivedJournalIssue {
    ArchivedJournalIssue {
        event_id: Some(record.canonical_entity_id.clone()),
        observation_id: record.observation_id.clone(),
        kind: ArchivedJournalIssueKind::Failed,
        detail,
        source_authority: record.source_authority.clone(),
    }
}

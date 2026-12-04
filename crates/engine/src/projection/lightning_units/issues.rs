#![doc = r" Lightning unit identities and review outcomes, with the counts each connection reports."]

use super::super::{
    ArchivedIssueAuthority, ArchivedJournalIssue, ArchivedJournalIssueKind, ProjectionError,
    archived_issue_detail, unit_issue::unit_issue,
};
use clams_journal::artifact::UnitIssue;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{
    ISSUE_CODE_LIGHTNING_FAILED, ISSUE_CODE_LIGHTNING_NEEDS_REVIEW, ISSUE_CODE_LIGHTNING_SKIPPED,
    UNIT_KIND_LIGHTNING_HASH, UNIT_KIND_LIGHTNING_RECORD,
};
use std::collections::BTreeMap;

#[doc = r" The unit of source facts an issue belongs to."]
pub(in crate::projection) enum Unit<'a> {
    #[doc = r" The records settled together under one correlation of one partition."]
    Hash {
        partition: &'a str,
        correlation: &'a [u8],
    },
    #[doc = r" One record that settles alone, named by its observation."]
    Record { observation_id: &'a str },
}

impl Unit<'_> {
    #[doc = r" The stored kind and key of this Lightning source unit."]
    pub(in crate::projection) fn identity(&self) -> (i64, Vec<u8>) {
        match self {
            Self::Hash {
                partition,
                correlation,
            } => {
                let mut key = partition.as_bytes().to_vec();
                key.extend_from_slice(correlation);
                (UNIT_KIND_LIGHTNING_HASH, key)
            }
            Self::Record { observation_id } => (
                UNIT_KIND_LIGHTNING_RECORD,
                observation_id.as_bytes().to_vec(),
            ),
        }
    }
}

#[doc = r" The issue code, unit kind, unit key and connection that share one ordinal sequence."]
type UnitSlot = (i64, i64, Vec<u8>, ConnectionId);

#[doc = r" Every Lightning issue of one process run, each stored once under its stable key."]
#[derive(Default)]
pub(in crate::projection) struct Issues {
    items: BTreeMap<String, UnitIssue>,
    details: BTreeMap<UnitSlot, Vec<Vec<u8>>>,
}

type IssueDetailSlot = (i64, i64, Vec<u8>, Option<ConnectionId>, Vec<u8>);

impl Issues {
    pub(in crate::projection) fn push(
        &mut self,
        unit: &Unit<'_>,
        connection: ConnectionId,
        issue: &ArchivedJournalIssue,
    ) -> Result<(), ProjectionError> {
        let detail = archived_issue_detail(&ArchivedIssueAuthority::Root, issue)?;
        let (unit_kind, unit_key) = unit.identity();
        let code = match issue.kind {
            ArchivedJournalIssueKind::Skipped => ISSUE_CODE_LIGHTNING_SKIPPED,
            ArchivedJournalIssueKind::NeedsReview => ISSUE_CODE_LIGHTNING_NEEDS_REVIEW,
            ArchivedJournalIssueKind::Failed => ISSUE_CODE_LIGHTNING_FAILED,
        };
        let details = self
            .details
            .entry((code, unit_kind, unit_key.clone(), connection))
            .or_default();
        if details.contains(&detail) {
            return Ok(());
        }
        let ordinal = u32::try_from(details.len())
            .map_err(ProjectionError::invalid_because("Lightning issue ordinal"))?;
        details.push(detail.clone());
        let mut stored = unit_issue(code, unit_kind, unit_key, Some(connection), ordinal, detail);
        stored.event_id.clone_from(&issue.event_id);
        self.items.insert(stored.issue_key.clone(), stored);
        Ok(())
    }

    pub(in crate::projection) fn extend_from(
        &mut self,
        other: Self,
    ) -> Result<(), ProjectionError> {
        if other.items.is_empty() {
            return Ok(());
        }
        let mut by_slot: BTreeMap<IssueDetailSlot, Option<String>> = BTreeMap::new();
        for item in other.items.into_values() {
            by_slot.insert(
                (
                    item.code,
                    item.unit_kind,
                    item.unit_key,
                    item.connection_id,
                    item.detail,
                ),
                item.event_id,
            );
        }
        for (slot, details) in other.details {
            let (code, unit_kind, unit_key, connection) = slot;
            for detail in details {
                let target = self
                    .details
                    .entry((code, unit_kind, unit_key.clone(), connection))
                    .or_default();
                if target.contains(&detail) {
                    continue;
                }
                let ordinal = u32::try_from(target.len())
                    .map_err(ProjectionError::invalid_because("Lightning issue ordinal"))?;
                target.push(detail.clone());
                let event_id = by_slot
                    .remove(&(
                        code,
                        unit_kind,
                        unit_key.clone(),
                        Some(connection),
                        detail.clone(),
                    ))
                    .flatten();
                let mut stored = unit_issue(
                    code,
                    unit_kind,
                    unit_key.clone(),
                    Some(connection),
                    ordinal,
                    detail,
                );
                stored.event_id = event_id;
                self.items.insert(stored.issue_key.clone(), stored);
            }
        }
        Ok(())
    }

    pub(in crate::projection) fn into_issues(self) -> Vec<UnitIssue> {
        self.items.into_values().collect()
    }
}

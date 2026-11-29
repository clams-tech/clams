#![doc = "Collects and records `NeedsReview` issues for stale account overrides and incompatible event custody."]

use rusqlite::{Connection, params};
use serde::Serialize;

use crate::ISSUE_CODE_METADATA_REVIEW;
use crate::api::StorageError;
use crate::codec::map_sql_error;

#[derive(Serialize)]
struct MetadataReviewPayload<'a> {
    metadata_review: &'static str,
    journal_id: &'a str,
    event_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    line_id: Option<&'a str>,
    reason: &'a str,
}

pub(crate) struct PendingMetadataIssue {
    pub(crate) issue_key: String,
    pub(crate) event_id: String,
    pub(crate) journal_id: String,
    pub(crate) unit_kind: i64,
    pub(crate) unit_key: Vec<u8>,
    pub(crate) detail: Vec<u8>,
}

pub(in crate::write) fn record_metadata_review_issues(
    connection: &Connection,
) -> Result<(), StorageError> {
    connection
        .execute(
            "DELETE FROM issues WHERE code = ?1",
            params![ISSUE_CODE_METADATA_REVIEW],
        )
        .map_err(|error| map_sql_error("clearing prior metadata review issues", error))?;
    let issues = collect_metadata_review_issues(connection)?;
    if issues.is_empty() {
        return Ok(());
    }
    let mut insert = connection
        .prepare_cached(
            "INSERT INTO issues(issue_key, code, unit_kind, unit_key, connection_id, detail, event_id, journal_id) VALUES(?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7)",
        )
        .map_err(|error| map_sql_error("preparing metadata review issue insert", error))?;
    for issue in issues {
        insert
            .execute(params![
                issue.issue_key,
                ISSUE_CODE_METADATA_REVIEW,
                issue.unit_kind,
                issue.unit_key,
                issue.detail,
                issue.event_id,
                issue.journal_id,
            ])
            .map_err(|error| map_sql_error("writing metadata review issue", error))?;
    }
    Ok(())
}

pub(crate) fn collect_metadata_review_issues(
    connection: &Connection,
) -> Result<Vec<PendingMetadataIssue>, StorageError> {
    let mut issues = collect_stale_adjustment_issues(connection)?;
    let evaluated = crate::custody::evaluate_connection_custody(connection)?;
    for item in evaluated.incompatible {
        let reason = format!(
            "{}; clear custody with `clams metadata custody clear '{}' --yes`",
            item.reason, item.event_id
        );
        let detail = encode_payload(&MetadataReviewPayload {
            metadata_review: "incompatible_custody",
            journal_id: &item.journal_id,
            event_id: &item.event_id,
            line_id: None,
            reason: &reason,
        })?;
        issues.push(PendingMetadataIssue {
            issue_key: format!("metadata:incompatible-custody:{}", item.journal_id),
            event_id: item.event_id,
            journal_id: item.journal_id,
            unit_kind: item.unit_kind,
            unit_key: item.unit_key,
            detail,
        });
    }
    issues.sort_by(|left, right| left.issue_key.cmp(&right.issue_key));
    Ok(issues)
}

fn collect_stale_adjustment_issues(
    connection: &Connection,
) -> Result<Vec<PendingMetadataIssue>, StorageError> {
    let operation = "finding stale journal account overrides";
    let mut statement = connection
        .prepare_cached(
            "SELECT a.event_id, a.journal_id, a.line_id, j.unit_kind, j.unit_key \
             FROM main.journal_account_adjustments a \
             JOIN journals j ON j.journal_id = a.journal_id AND j.canonical_entity_id = a.event_id \
             WHERE NOT EXISTS ( \
                 SELECT 1 FROM postings p \
                 JOIN posting_lines l ON l.line_key = p.line_key \
                 WHERE p.journal_key = j.journal_key AND l.line_id = a.line_id \
             ) \
             ORDER BY a.journal_id, a.line_id",
        )
        .map_err(|error| map_sql_error(operation, error))?;
    let mut rows = statement
        .query([])
        .map_err(|error| map_sql_error(operation, error))?;
    let mut issues = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| map_sql_error(operation, error))?
    {
        let event_id: String = row
            .get(0)
            .map_err(|error| map_sql_error(operation, error))?;
        let journal_id: String = row
            .get(1)
            .map_err(|error| map_sql_error(operation, error))?;
        let line_id: String = row
            .get(2)
            .map_err(|error| map_sql_error(operation, error))?;
        let unit_kind: i64 = row
            .get(3)
            .map_err(|error| map_sql_error(operation, error))?;
        let unit_key: Vec<u8> = row
            .get(4)
            .map_err(|error| map_sql_error(operation, error))?;
        let reason = format!(
            "saved account override for posting line `{line_id}` no longer matches any line in journal `{journal_id}`; clear it with `clams metadata clear '{event_id}' --account '{journal_id}={line_id}' --yes`"
        );
        let detail = encode_payload(&MetadataReviewPayload {
            metadata_review: "stale_account_adjustment",
            journal_id: &journal_id,
            event_id: &event_id,
            line_id: Some(&line_id),
            reason: &reason,
        })?;
        issues.push(PendingMetadataIssue {
            issue_key: format!("metadata:stale-account-adjustment:{journal_id}:{line_id}"),
            event_id,
            journal_id,
            unit_kind,
            unit_key,
            detail,
        });
    }
    Ok(issues)
}

fn encode_payload(payload: &MetadataReviewPayload<'_>) -> Result<Vec<u8>, StorageError> {
    serde_json::to_vec(payload)
        .map_err(|error| StorageError::backend("encoding metadata review issue detail", error))
}

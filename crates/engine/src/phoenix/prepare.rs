#![doc = "Prepares Phoenix CSV bytes and policy into bounded import inputs."]

use super::{PhoenixImportError, PhoenixImportRequest, identity};
use crate::cause::because;
use crate::statement::{
    MAX_POLICY_BYTES, encode_bounded, next_revision, pending_corrections, require_all_applied,
};
use clams_core::phoenix::{PhoenixRowComposition, compose_phoenix_row};
use clams_journal::statement::{StatementDisposition, StatementEvent};
use clams_source::phoenix::PhoenixRow;
use clams_storage_sqlite::api::statement::StatementEventChange;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MAX_PHOENIX_FIELD_BYTES: usize = 512;
pub(super) const MAX_PHOENIX_COLUMNS: usize = 64;
const IDENTITY_CONFLICT: &str =
    "Phoenix source UUID has conflicting row evidence, payment kind, or network";

pub(super) fn policy_binding(
    policy: &super::PhoenixStatementPolicy,
) -> Result<String, PhoenixImportError> {
    encode_policy_bounded(policy, "Phoenix policy exceeds archive bound")
}

pub(super) fn events(
    request: &PhoenixImportRequest,
    archive_id: &str,
    rows: &[PhoenixRow],
    identity_conflicts: &BTreeSet<String>,
) -> Result<Vec<StatementEventChange>, PhoenixImportError> {
    let mut corrections = pending_corrections(&request.corrections)?;
    let mut events = BTreeMap::<String, StatementEventChange>::new();
    for row in rows {
        let id = event_id(request, archive_id, row);
        let meaning = row_binding(row)?;
        if let Some(previous) = events.get_mut(&id) {
            if previous.event.evidence_binding != meaning {
                previous.event.disposition = StatementDisposition::Review {
                    reason: IDENTITY_CONFLICT.into(),
                };
            }
            continue;
        }
        let expected_revision = corrections.remove(id.as_str());
        let revision = next_revision(expected_revision)?;
        let composed_disposition =
            match compose_phoenix_row(row, &request.policy.context, revision)? {
                PhoenixRowComposition::Supported(endpoint) => {
                    StatementDisposition::Endpoint((*endpoint).into())
                }
                PhoenixRowComposition::Review(reason) => StatementDisposition::Review {
                    reason: serde_json::to_string(&reason)?,
                },
            };
        let disposition = if identity_conflicts.contains(&id) {
            StatementDisposition::Review {
                reason: IDENTITY_CONFLICT.into(),
            }
        } else {
            composed_disposition
        };
        events.insert(
            id.clone(),
            StatementEventChange {
                expected_revision,
                event: StatementEvent {
                    id,
                    archive_id: archive_id.to_owned(),
                    row_number: Some(row.provenance.row_number),
                    evidence_binding: meaning,
                    disposition,
                },
            },
        );
    }
    require_all_applied(&corrections)?;
    if events.is_empty() {
        return Err(PhoenixImportError::Invalid(
            "Phoenix statement has no data rows",
        ));
    }
    Ok(events.into_values().collect())
}

pub(crate) fn row_binding(row: &PhoenixRow) -> Result<String, PhoenixImportError> {
    encode_policy_bounded(
        &(&row.evidence, &row.outcome),
        "Phoenix row evidence exceeds archive bound",
    )
}

fn encode_policy_bounded(
    value: &impl serde::Serialize,
    message: &'static str,
) -> Result<String, PhoenixImportError> {
    encode_bounded(value, MAX_POLICY_BYTES).map_err(because(PhoenixImportError::Invalid(message)))
}

pub(crate) fn event_id(
    request: &PhoenixImportRequest,
    archive_id: &str,
    row: &PhoenixRow,
) -> String {
    if let Some(id) = identity::event_id(&request.policy.context, row) {
        return id;
    }
    let digest = Sha256::digest(archive_id.as_bytes());
    format!("phoenix-review:{digest:x}:{}", row.provenance.row_number)
}

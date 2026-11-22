#![doc = "Prepares Custom CSV bytes and policy into bounded import inputs."]

use super::{CustomImportError, CustomImportRequest, identity};
use crate::statement::{
    MAX_POLICY_BYTES, encode_bounded, next_revision, pending_corrections, require_all_applied,
};
use clams_core::custom::{CustomRowComposition, compose_custom_row};
use clams_journal::statement::{StatementDisposition, StatementEvent};
use clams_source::custom::CustomRow;
use clams_storage_sqlite::api::statement::StatementEventChange;
use std::collections::BTreeMap;

pub(super) fn policy_binding(
    policy: &super::CustomStatementPolicy,
) -> Result<String, CustomImportError> {
    Ok(encode_bounded(policy, MAX_POLICY_BYTES)?)
}

pub(super) fn events(
    request: &CustomImportRequest,
    archive_id: &str,
    rows: &[CustomRow],
    policy_binding: &str,
) -> Result<Vec<StatementEventChange>, CustomImportError> {
    let mut corrections = pending_corrections(&request.corrections)?;
    let binder = identity::RowBinder::new(policy_binding);
    let mut events = BTreeMap::new();
    for row in rows {
        let id = identity::event_id(request.policy.context.owned_connection, archive_id, row);
        let expected_revision = corrections.get(id.as_str()).copied();
        let disposition = match compose_custom_row(
            row,
            &request.policy.context,
            next_revision(expected_revision)?,
        )? {
            CustomRowComposition::Skipped => continue,
            CustomRowComposition::Endpoint(endpoint) => {
                StatementDisposition::Endpoint(endpoint.into())
            }
            CustomRowComposition::Trade(trade) => StatementDisposition::Trade(trade),
            CustomRowComposition::Movement(movement) => StatementDisposition::Movement(movement),
            CustomRowComposition::Review(reason) => StatementDisposition::Review {
                reason: serde_json::to_string(&reason)?,
            },
        };
        corrections.remove(id.as_str());
        let change = StatementEventChange {
            expected_revision,
            event: StatementEvent {
                id: id.clone(),
                archive_id: archive_id.to_owned(),
                row_number: Some(row.provenance.row_number),
                evidence_binding: binder.bind(row)?,
                disposition,
            },
        };
        if events.insert(id, change).is_some() {
            return Err(CustomImportError::Invalid(
                "Custom decoder produced duplicate event identity",
            ));
        }
    }
    require_all_applied(&corrections)?;
    Ok(events.into_values().collect())
}

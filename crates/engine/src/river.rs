#![doc = r" Durable bounded River Account Activity import, independent of node protocols."]
pub(crate) mod identity;
mod model;
mod workflow;
pub use workflow::StandardRiverImportRequest;
pub use model::*;

use crate::statement::Original;
use crate::statement::import::{self, FileIdentity, ImportPlan};
use crate::{Engine, StatementImportReceipt};
use clams_core::river::{RiverRowComposition, compose_river_row};
use clams_journal::statement::{
    MAX_STATEMENT_EVENT_ID_BYTES, MAX_STATEMENT_ORIGINAL_BYTES, StatementDisposition,
    StatementEvent, StatementSourceRow,
};
use clams_source::river::{
    RiverLimits, RiverRow, account_activity_mapping, decode_mapped_activity,
};
use clams_storage_sqlite::api::statement::StatementEventChange;
use std::collections::BTreeMap;

pub(crate) const RIVER_SOURCE: &str = "river-account-activity-v1";

impl Engine {
    #[doc = r" Stores the exact original once, parses it once and interprets managed events, all in one commit."]
    #[doc = r""]
    #[doc = r" The file is keyed by its content, so importing the identical file again changes nothing."]
    #[doc = r" Changed facts require an explicit correction expectation; arrival time never"]
    #[doc = r" authorizes replacement."]
    #[doc = r" # Errors"]
    #[doc = r" Returns bound, policy, storage or decode errors. A file that cannot be decoded"]
    #[doc = r" stores nothing: no original, no file review and no issue."]
    pub fn import_river_statement(
        &mut self,
        request: &RiverImportRequest,
    ) -> Result<StatementImportReceipt, RiverImportError> {
        if request.original.len() > MAX_STATEMENT_ORIGINAL_BYTES {
            return Err(RiverImportError::Invalid(
                "River archive exceeds input bound",
            ));
        }
        let policy_binding = request.policy_binding()?;
        let identity = request.file_identity(&policy_binding);
        let archive_id = identity.archive_id();
        if request.corrections.is_empty()
            && let Some(receipt) = import::already_imported(&self.store, &archive_id)?
        {
            return Ok(receipt);
        }
        let plan = request.prepare_import(&identity, &archive_id)?;
        Ok(import::commit(&mut self.store, plan)?)
    }
}

impl RiverImportRequest {
    fn policy_binding(&self) -> Result<String, RiverImportError> {
        let binding = serde_json::to_string(&self.policy)?;
        if binding.len() > crate::statement::MAX_POLICY_BYTES {
            return Err(RiverImportError::Invalid(
                "River policy exceeds archive bound",
            ));
        }
        Ok(binding)
    }

    fn file_identity<'a>(&'a self, policy_binding: &'a str) -> FileIdentity<'a> {
        FileIdentity {
            source: RIVER_SOURCE,
            wallet: self.policy.context.owned_connection,
            policy_binding,
            original: &self.original,
        }
    }

    fn prepare_import(
        &self,
        identity: &FileIdentity<'_>,
        archive_id: &str,
    ) -> Result<ImportPlan, RiverImportError> {
        let builtin;
        let mapping = if let Some(mapping) = &self.policy.mapping {
            mapping
        } else {
            builtin = account_activity_mapping();
            &builtin
        };
        let statement = decode_mapped_activity(
            &self.original,
            RiverLimits {
                max_bytes: MAX_STATEMENT_ORIGINAL_BYTES,
                max_field_bytes: 4096,
                max_columns: 64,
            },
            mapping,
        )?;
        Ok(ImportPlan {
            layout_index: statement.layout_index,
            archive: import::archive(identity, self.imported_at_millis),
            original: self.original.clone(),
            rows: source_rows(self, archive_id, &statement.rows)?,
            events: prepare_events(self, archive_id, &statement.rows)?,
            now_millis: self.imported_at_millis,
        })
    }
}

fn source_rows(
    request: &RiverImportRequest,
    archive_id: &str,
    rows: &[RiverRow],
) -> Result<Vec<StatementSourceRow>, RiverImportError> {
    let wallet = request.policy.context.owned_connection;
    let conflicts = identity::conflicts(wallet, archive_id, rows)?;
    rows.iter()
        .map(|row| {
            let ambiguous = conflicts.contains(&identity::event_id(wallet, archive_id, row));
            Ok(import::source_row(
                &Original::River(Box::new(row.clone())),
                ambiguous,
            )?)
        })
        .collect()
}

fn prepare_events(
    request: &RiverImportRequest,
    archive_id: &str,
    rows: &[RiverRow],
) -> Result<Vec<StatementEventChange>, RiverImportError> {
    let mut corrections = BTreeMap::new();
    for correction in &request.corrections {
        if correction.event_id.len() > MAX_STATEMENT_EVENT_ID_BYTES {
            return Err(RiverImportError::Invalid(
                "River correction identity exceeds bound",
            ));
        }
        if corrections
            .insert(correction.event_id.as_str(), correction.expected_revision)
            .is_some()
        {
            return Err(RiverImportError::Invalid(
                "duplicate River correction authority",
            ));
        }
    }
    let mut events = BTreeMap::<String, StatementEventChange>::new();
    let conflicts = identity::conflicts(request.policy.context.owned_connection, archive_id, rows)?;
    for row in rows {
        let id = identity::event_id(request.policy.context.owned_connection, archive_id, row);
        if events.contains_key(&id) {
            continue;
        }
        let meaning = identity::row_binding(row)?;
        let expected_revision = corrections.remove(id.as_str());
        let revision = expected_revision
            .map_or(Some(1), |value| value.0.checked_add(1))
            .ok_or(RiverImportError::Invalid("River event revision overflow"))?;
        let composed_disposition = match compose_river_row(row, &request.policy.context, revision)?
        {
            RiverRowComposition::Supported(endpoint) => {
                StatementDisposition::Endpoint(endpoint.into())
            }
            RiverRowComposition::Trade(trade) => StatementDisposition::Trade(trade),
            RiverRowComposition::Movement(movement) => StatementDisposition::Movement(movement),
            RiverRowComposition::Skipped => continue,
            RiverRowComposition::Review(reason) => StatementDisposition::Review {
                reason: serde_json::to_string(&reason)?,
            },
        };
        let disposition = if conflicts.contains(&id) {
            StatementDisposition::Review {
                reason: "conflicting provider reference in original statement; inspect all matching rows".into(),
            }
        } else {
            composed_disposition
        };
        let event = StatementEvent {
            id: id.clone(),
            archive_id: archive_id.to_owned(),
            row_number: Some(row.provenance.row_number),
            evidence_binding: meaning,
            disposition,
        };
        events.insert(
            id,
            StatementEventChange {
                event,
                expected_revision,
            },
        );
    }
    if !corrections.is_empty() {
        return Err(RiverImportError::Invalid(
            "River correction names an absent event",
        ));
    }
    if events.is_empty() {
        return Err(RiverImportError::Invalid(
            "River statement has no row to book",
        ));
    }
    Ok(events.into_values().collect())
}

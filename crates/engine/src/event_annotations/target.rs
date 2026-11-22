#![doc = "Resolves annotation targets from retained journals, issues and source-backed statement rows."]

use crate::{EngineRead, statement::Original};
use clams_ledger::ConnectionId;
use clams_source::EventId;
use clams_storage_sqlite::api::StorageError;

impl EngineRead<'_> {
    #[doc = "Returns a retained, classification-stable event identity, or absence for unknown and provenance-only keys."]
    #[doc = "# Errors"]
    #[doc = "Returns malformed retained evidence or storage failures."]
    pub fn annotation_event_id(&self, id: &str) -> Result<Option<EventId>, StorageError> {
        if let Some(event) = self.statement_event(id)? {
            let Some(row_number) = event.event.row_number else {
                return Ok(None);
            };
            let archive = self
                .statement_archive(&event.event.archive_id)?
                .ok_or_else(|| StorageError::Corruption("statement event has no archive".into()))?;
            let wallet: ConnectionId = archive
                .archive
                .wallet_id
                .parse()
                .map_err(StorageError::corrupt_because("invalid statement wallet"))?;
            let row = self
                .view()
                .statement_source_rows(
                    &event.event.archive_id,
                    row_number.saturating_sub(1),
                    std::num::NonZeroU32::MIN,
                )?
                .into_iter()
                .find(|row| row.row_number == row_number)
                .ok_or_else(|| {
                    StorageError::Corruption("statement event has no original row".into())
                })?;
            let original: Original = serde_json::from_slice(&row.record).map_err(
                StorageError::corrupt_because("invalid original statement row"),
            )?;
            let source_id = source_event_id(wallet, &original);
            return source_id
                .filter(|source| source == id)
                .map(|source| {
                    EventId::new(&source)
                        .map_err(StorageError::corrupt_because("invalid retained event ID"))
                })
                .transpose();
        }
        if self.view().event_has_journal_or_issue(id)? {
            return EventId::new(id)
                .map(Some)
                .map_err(StorageError::corrupt_because("invalid retained event ID"));
        }
        Ok(None)
    }
}

fn source_event_id(wallet: ConnectionId, original: &Original) -> Option<String> {
    match original {
        Original::Phoenix(row) => crate::phoenix::identity::canonical_source_id(row)
            .map(|native| clams_source::phoenix::statement_event_id(wallet, native)),
        Original::Custom(row) => crate::custom::identity::source_event_id(wallet, row),
        Original::River(row) => crate::river::identity::source_event_id(wallet, row),
        Original::Onchain(row) => row.txid.map(|txid| format!("{wallet}:{txid}")),
        Original::Liquid(row) => row
            .txid
            .map(|txid| crate::liquid_csv::event_id(wallet, txid)),
    }
}

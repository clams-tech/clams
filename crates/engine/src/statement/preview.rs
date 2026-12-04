#![doc = "Read-only mapping previews from the same rows and dispositions prepared for import."]

use super::import::ImportPlan;
use clams_journal::statement::StatementDisposition;
use serde::Serialize;
use std::collections::BTreeMap;

#[doc = "Source rows in CSV order, with the facts selected by the mapper before storage conflict resolution."]
#[non_exhaustive]
#[derive(Debug, Serialize)]
pub struct StatementPreview {
    #[doc = "Zero-based layout selected by the header."]
    pub layout_index: usize,
    #[doc = "Content and policy identity that import will use."]
    pub archive_id: String,
    #[doc = "All original row locations, including reviewed and skipped rows."]
    pub rows: Vec<StatementPreviewRow>,
}

#[doc = "The source facts and prospective event attributed to a CSV row."]
#[non_exhaustive]
#[derive(Debug, Serialize)]
pub struct StatementPreviewRow {
    #[doc = "One-based data row, excluding headers."]
    pub row_number: u64,
    #[doc = "The mapped record including its family-specific review or selected values."]
    pub source: serde_json::Value,
    #[doc = "The economic event prepared at this row, absent for skipped or coalesced rows."]
    pub event: Option<PreviewEvent>,
}

#[doc = "An event as composed before existing archived events are considered."]
#[non_exhaustive]
#[derive(Debug, Serialize)]
pub struct PreviewEvent {
    #[doc = "Stable event identity or archive-local review identity."]
    pub id: String,
    #[doc = "Validated transfer, trade, movement or review with its reason."]
    pub disposition: StatementDisposition,
}

impl ImportPlan {
    pub(crate) fn preview(self) -> Result<StatementPreview, serde_json::Error> {
        let mut events = self
            .events
            .into_iter()
            .filter_map(|change| {
                let event = change.event;
                Some((
                    event.row_number?,
                    PreviewEvent {
                        id: event.id,
                        disposition: event.disposition,
                    },
                ))
            })
            .collect::<BTreeMap<_, _>>();
        let rows = self
            .rows
            .into_iter()
            .map(|row| {
                Ok(StatementPreviewRow {
                    row_number: row.row_number,
                    source: serde_json::from_slice(&row.record)?,
                    event: events.remove(&row.row_number),
                })
            })
            .collect::<Result<_, serde_json::Error>>()?;
        Ok(StatementPreview {
            layout_index: self.layout_index,
            archive_id: self.archive.id,
            rows,
        })
    }
}

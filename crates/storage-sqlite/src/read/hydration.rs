#![doc = "Column list and row decoder for a published generation row."]

use crate::api::PublishedGeneration;
use clams_ledger::{Generation, Revision};

#[doc = "Columns of `generations` in the order `row_generation` decodes them."]
pub(crate) const GENERATION_COLUMNS: &str = "generation,covered_revision,chart_revision,code_version,coverage,issue_count,journal_count,row_count";

pub(crate) fn row_generation(row: &rusqlite::Row<'_>) -> rusqlite::Result<PublishedGeneration> {
    Ok(PublishedGeneration {
        generation: Generation(row.get(0)?),
        covered_revision: Revision(row.get(1)?),
        chart_revision: Revision(row.get(2)?),
        code_version: row.get(3)?,
        coverage: crate::codec::decode_coverage(&row.get::<_, String>(4)?)?,
        issue_count: row.get(5)?,
        journal_count: row.get(6)?,
        row_count: row.get(7)?,
    })
}

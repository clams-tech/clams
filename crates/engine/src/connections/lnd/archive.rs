#![doc = r" Reads LND records from the compact archive for journal processing."]

pub(crate) mod observations;
mod plan;

pub(crate) use observations::{
    ArchiveSource, archived_records, closed_with_push, record_count, visit_archived_records,
};
pub(crate) use plan::{ArchiveInput, archive_plan};

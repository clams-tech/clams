#![doc = r" Reads LND records from the compact archive for journal processing."]

pub(crate) mod observations;

pub(crate) use observations::{
    ArchiveSource, archived_records, closed_with_push, record_count, visit_archived_records,
};

#[doc = r" Settings of the archived sync behind a planned journal source."]
#[derive(Clone)]
pub(crate) struct ArchiveInput {
    pub(crate) settings: clams_storage_sqlite::api::catalogue::LndConnectionConfiguration,
}

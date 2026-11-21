#![doc = r" Reads Core Lightning records from the compact archive for journal processing."]

mod native;
pub(crate) mod observations;

pub(crate) use native::{
    native_archive, native_records, native_transaction, reported_tip, row_txid,
};
pub(crate) use observations::{
    ArchiveSource, archived_records, record_count, visit_archived_records,
};

#[doc = r" Settings of the archived sync behind a planned journal source."]
#[derive(Clone)]
pub(crate) struct ArchiveInput {
    pub(crate) settings: clams_storage_sqlite::api::catalogue::CoreLnConnectionConfiguration,
}

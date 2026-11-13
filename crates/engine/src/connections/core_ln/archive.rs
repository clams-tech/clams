#![doc = r" Reads Core Lightning records from the compact archive for journal processing."]

mod native;
pub(crate) mod observations;
mod plan;

pub(crate) use native::{
    native_archive, native_records, native_transaction, reported_tip, row_txid,
};
pub(crate) use observations::{
    ArchiveSource, archived_records, record_count, visit_archived_records,
};
pub(crate) use plan::{ArchiveInput, archive_plan};

#[doc = r" Completion time of the stored sync, absent when none completed under the connection's"]
#[doc = r" current profile: evidence acquired under another profile is not presented as current."]
pub(crate) fn completed_at(
    resume: &clams_storage_sqlite::ClnResume,
    settings: &clams_storage_sqlite::api::catalogue::CoreLnConnectionConfiguration,
) -> Option<u64> {
    resume
        .completed_at
        .filter(|_| resume.profile == Some(super::sync::profile_code(settings.sync_profile)))
}

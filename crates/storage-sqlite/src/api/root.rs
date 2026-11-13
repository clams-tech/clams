#![doc = r" Root format version, engine kind, root information and the root-wide size ceilings."]

use super::{Deserialize, Serialize, StorageError, Uuid, uuid_serde};

#[doc = r" Current engine-neutral root format."]
pub const ROOT_FORMAT_VERSION: u32 = 1;
#[doc = r" Default maximum rows in an interactive page."]
pub const MAX_PAGE_ROWS: u32 = 1_000;
#[doc = r" Maximum provider fact bytes retained in one bounded fetch batch."]
pub const MAX_PAGE_BYTES: u64 = 4 * 1024 * 1024;
#[doc = r" Maximum encoded bytes of one metadata operation."]
pub const MAX_INGEST_DERIVED_BYTES: u64 = 32 * 1024 * 1024;
#[doc = r" Maximum UTF-8 bytes in one durable source record identity or graph label."]
pub const MAX_DURABLE_IDENTITY_BYTES: usize = 4 * 1024;
use clams_ledger::{Generation, Revision};

#[doc = r" Durable engine identity recorded in a root."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum EngineKind {
    #[doc = r" `SQLite` adapter."]
    Sqlite,
}

#[doc = r" Immutable root identity and current revision state."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RootInfo {
    #[doc = "Selected reporting fiat asset, absent until setup chooses one. Explicit report currencies override it."]
    #[serde(with = "super::serialization::optional_asset_id")]
    pub reporting_currency: Option<clams_ledger::AssetId>,
    #[doc = r" Stable identity preserved across logical conversion."]
    #[serde(with = "uuid_serde")]
    pub root_id: Uuid,
    #[doc = r" Adapter which owns the physical files."]
    pub engine: EngineKind,
    #[doc = r" Engine-neutral root format."]
    pub format_version: u32,
    #[doc = r" Monotonic incarnation changed by offline replacement."]
    pub instance_epoch: Generation,
    #[doc = r" Latest committed economic source/invalidation revision."]
    #[doc = r" Proof-backed operational acknowledgements may change logical metadata at"]
    #[doc = r" the same revision; use one read view for a stable multi-page traversal."]
    pub data_revision: Revision,
    #[doc = r" Latest committed journal-presentation metadata revision."]
    #[doc = r""]
    #[doc = r" This advances independently from source/canonical data so notes, tags,"]
    #[doc = r" exclusions, valuation overrides, and account presentation changes do"]
    #[doc = r" not invalidate journal facts or enqueue replay work."]
    pub journal_metadata_revision: Revision,
    #[doc = r" Latest committed revision of the chart of accounts or the asset catalogue."]
    #[doc = r""]
    #[doc = r" Journals depend on both, so a generation built at another chart revision is stale."]
    pub chart_revision: Revision,
}

#[doc = r" Returns the revision after `revision`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns invalid input when the revision would leave the portable counter range."]
pub fn next_revision(revision: Revision) -> Result<Revision, StorageError> {
    revision
        .checked_next()
        .ok_or_else(|| StorageError::InvalidInput("revision counter is exhausted".to_owned()))
}

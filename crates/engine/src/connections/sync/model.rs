#![doc = "Generic connection sync result model: rows, outcomes, details and reasons."]

mod detail;
mod evidence_reason;
mod outcome;
mod plugin_failure;
mod provider_reason;
mod reference;
mod request_reason;

pub use detail::ConnectionSyncFamilyDetail;
pub use evidence_reason::SyncEvidenceReason;
pub use outcome::{
    ConnectionSyncDisposition, ConnectionSyncError, ConnectionSyncRow, ConnectionSyncStatus,
    ConnectionSyncSummary, FullPassOutcome, LabeledSyncError, SyncCredentialAuthorityError,
};
pub use plugin_failure::PluginSyncFailure;
pub use provider_reason::SyncProviderReason;
pub use reference::{ConnectionSyncMaterialReference, SyncMaterialFile};
pub use request_reason::SyncRequestReason;

use clams_ledger::ConnectionId;
use clams_source::Timestamp;
use std::path::PathBuf;

#[doc = "Which active connection identities one sync invocation selects.\n"]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionSyncSelection {
    #[doc = "Sync exactly one connection identity.\n"]
    One(ConnectionId),
    #[doc = "Sync every active connection in canonical order.\n"]
    AllActive,
}

#[doc = "How selected connections advance their retained work.\n"]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionSyncAction {
    #[doc = "Resume the current retained work, or leave terminal/import rows unchanged.\n"]
    Resume,
    #[doc = "Ignore the stored cursors and fetch each connection's whole history again. Every fetched fact\n"]
    #[doc = "overwrites its archive row as it is committed, and the stored cursor is kept until the pass\n"]
    #[doc = "completes; a pass that completes then removes the rows the provider no longer returned and\n"]
    #[doc = "stores its own cursor in one final transaction. A pass that stops early removes nothing and\n"]
    #[doc = "leaves the old cursor, so the next sync resumes as before.\n"]
    Full,
}

#[doc = "Stable identities and caller-observed time for one sync invocation.\n"]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConnectionSyncInvocation {
    #[doc = "Caller-observed local time shared as nonsecret request input.\n"]
    pub observed_at: Timestamp,
}

#[doc = "Whether this application invocation reuses and remembers connection credentials."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionMaterialLifecycle {
    #[doc = "Read only explicitly supplied runtime files; never read or change remembered credentials."]
    RuntimeOnly,
    #[doc = "Reuse remembered credentials and retain a completely validated supplied replacement set."]
    Managed,
}

#[doc = "One complete generic Engine request for selecting, preparing and syncing connections.\n"]
pub struct ConnectionSyncRequest {
    #[doc = "Optional remote-DNS SOCKS5 proxy for transports supporting Tor."]
    pub tor_proxy: Option<clams_source::proxy::TorProxy>,
    #[doc = "Application-owned credential lifecycle for this invocation."]
    pub material_lifecycle: ConnectionMaterialLifecycle,
    #[doc = "One connection or the canonical set of every active connection.\n"]
    pub selection: ConnectionSyncSelection,
    #[doc = "Resume from the stored position, or fetch the whole history again.\n"]
    pub action: ConnectionSyncAction,
    #[doc = "Stable invocation identity and caller-observed time.\n"]
    pub invocation: ConnectionSyncInvocation,
    #[doc = "Absolute base used to resolve reference-only runtime material paths.\n"]
    pub material_base: PathBuf,
    #[doc = "Reference-only per-connection runtime credentials and authority assertions.\n"]
    pub materials: Vec<ConnectionSyncMaterialReference>,
}

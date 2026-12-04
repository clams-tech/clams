#![doc = "Generic connection sync result model: rows, outcomes, details and reasons."]

mod detail;
mod evidence_reason;
mod outcome;
mod plugin_failure;
mod provider_reason;
mod request_reason;

pub use detail::ConnectionSyncFamilyDetail;
pub use evidence_reason::SyncEvidenceReason;
pub use outcome::{
    ConnectionSyncDisposition, ConnectionSyncError, ConnectionSyncRow, ConnectionSyncStatus,
    ConnectionSyncSummary, FullPassOutcome, LabeledSyncError, SyncCredentialAuthorityError,
};
pub use plugin_failure::PluginSyncFailure;
pub use provider_reason::SyncProviderReason;
pub use request_reason::SyncRequestReason;

use clams_ledger::ConnectionId;
use clams_source::Timestamp;
use std::path::PathBuf;

#[doc = "Which active connection identities one sync invocation selects.\n"]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionSyncSelection {
    #[doc = "Sync exactly one connection identity.\n"]
    One(ConnectionId),
    #[doc = "Sync every active connection in canonical order.\n"]
    AllActive,
}

#[doc = "How selected connections advance their retained work.\n"]
#[non_exhaustive]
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
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConnectionSyncInvocation {
    #[doc = "Caller-observed local time shared as nonsecret request input.\n"]
    pub observed_at: Timestamp,
}

impl ConnectionSyncInvocation {
    #[doc = "Creates a sync invocation timestamped at `observed_at`."]
    #[must_use]
    pub const fn new(observed_at: Timestamp) -> Self {
        Self { observed_at }
    }
}

#[doc = "One complete generic Engine request for selecting, preparing and syncing connections.\n"]
#[non_exhaustive]
pub struct ConnectionSyncRequest {
    #[doc = "Optional remote-DNS SOCKS5 proxy for transports supporting Tor."]
    pub tor_proxy: Option<clams_source::proxy::TorProxy>,
    #[doc = "One connection or the canonical set of every active connection.\n"]
    pub selection: ConnectionSyncSelection,
    #[doc = "Resume from the stored position, or fetch the whole history again.\n"]
    pub action: ConnectionSyncAction,
    #[doc = "Stable invocation identity and caller-observed time.\n"]
    pub invocation: ConnectionSyncInvocation,
    #[doc = "Absolute base used to resolve a relative Bitcoin Core RPC cookie path.\n"]
    pub material_base: PathBuf,
}

impl ConnectionSyncRequest {
    #[doc = "Builds a generic Engine sync request without a Tor SOCKS5 proxy."]
    #[must_use]
    pub const fn new(
        selection: ConnectionSyncSelection,
        action: ConnectionSyncAction,
        invocation: ConnectionSyncInvocation,
        material_base: PathBuf,
    ) -> Self {
        Self {
            tor_proxy: None,
            selection,
            action,
            invocation,
            material_base,
        }
    }

    #[doc = "Sets the optional remote-DNS SOCKS5 Tor proxy used for `.onion` or Tor-routed transports."]
    #[must_use]
    pub fn with_tor_proxy(
        mut self,
        tor_proxy: impl Into<Option<clams_source::proxy::TorProxy>>,
    ) -> Self {
        self.tor_proxy = tor_proxy.into();
        self
    }
}

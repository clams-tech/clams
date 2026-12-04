#![doc = "Phoenixd connection request types, including credential-free configuration replacement."]

use super::config::PhoenixdState;
use clams_ledger::ConnectionId;
use clams_ledger::{Generation, Revision};
use clams_storage_sqlite::api::catalogue::PhoenixdConnectionConfiguration;
use clams_storage_sqlite::{PhoenixdDirection, PhoenixdTraversal};
use serde::Serialize;
use std::fmt;

#[doc = r" Exact credential-free replacement of one registered Phoenixd configuration."]
#[non_exhaustive]
#[derive(Clone)]
pub struct ConfigurePhoenixdConnectionRequest {
    #[doc = r" Registered Phoenixd sync connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Complete public node, network, endpoint, and resource bounds."]
    pub configuration: PhoenixdConnectionConfiguration,
}

impl ConfigurePhoenixdConnectionRequest {
    #[doc = r" Builds a credential-free configuration replacement request."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        configuration: PhoenixdConnectionConfiguration,
    ) -> Self {
        Self {
            connection_id,
            configuration,
        }
    }
}

#[doc = r" Native JSON traversal coverage; Phoenixd pages never prove complete history."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoenixdHistoryCoverage {
    #[doc = r" Traversal resumed from per-direction cursors and unfinished offsets."]
    Partial,
}

#[doc = r" Safe current state without endpoint, node key, response bytes, or credentials."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PhoenixdSyncStatus {
    #[doc = r" Current connection generation."]
    pub connection_generation: Generation,
    #[doc = r" Current configuration revision."]
    pub configuration_revision: Revision,
    #[doc = r" Unix milliseconds the next incoming request starts from, once one completed."]
    pub incoming_cursor_millis: Option<u64>,
    #[doc = r" Unix milliseconds the next outgoing request starts from, once one completed."]
    pub outgoing_cursor_millis: Option<u64>,
    #[doc = r" Number of archived native payments."]
    pub payments: u64,
    #[doc = r" Explicitly partial native-history coverage."]
    pub coverage: PhoenixdHistoryCoverage,
}

pub(super) struct Active {
    pub(super) direction: PhoenixdDirection,
    pub(super) traversal: PhoenixdTraversal,
}

#[doc = r" Offline session pinned to one credential-free configuration and one traversal."]
pub struct PhoenixdSyncSession {
    pub(super) state: PhoenixdState,
    pub(super) remaining: Vec<PhoenixdDirection>,
    pub(super) active: Option<Active>,
    pub(super) full: Option<FullPhoenixd>,
}

#[doc = r" A full resync of both directions: its revision mark and the newest completion each finished"]
#[doc = r" direction saw, stored together once the last direction finishes."]
pub(super) struct FullPhoenixd {
    pub(super) resync: crate::connections::full_resync::FullResync,
    pub(super) incoming: Option<u64>,
    pub(super) outgoing: Option<u64>,
}

impl fmt::Debug for PhoenixdSyncSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PhoenixdSyncSession(<redacted>)")
    }
}

impl PhoenixdSyncStatus {
    #[doc = r" Whether any traversal has stored a cursor for this connection."]
    #[must_use]
    pub const fn is_synced(&self) -> bool {
        self.incoming_cursor_millis.is_some() || self.outgoing_cursor_millis.is_some()
    }
}

#[doc = r" Runtime-only asserted limited credential and HTTP client."]
#[doc = r""]
#[doc = r" This value is neither serializable nor persistable. Construction means only"]
#[doc = r" that the caller asserted the password came from Phoenixd limited-access setup;"]
#[doc = r" Phoenixd exposes no endpoint that can remotely prove that restriction."]
pub struct PhoenixdRuntimeAccess {
    pub(super) connection_id: ConnectionId,
    pub(super) connection_generation: Generation,
    pub(super) configuration_revision: Revision,
    pub(super) client: clams_phoenixd::Client,
}

impl fmt::Debug for PhoenixdRuntimeAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PhoenixdRuntimeAccess(<redacted>)")
    }
}

#![doc = "NWC connection request types, including credential-free configuration replacement."]

use super::config::ValidatedNwcState;
use clams_ledger::ConnectionId;
use clams_ledger::{Generation, Revision};
use clams_storage_sqlite::NwcCursor;
use serde::Serialize;
use std::fmt;

#[doc = r" Replacement of one registered NWC configuration from the wallet's pairing string."]
#[non_exhaustive]
pub struct ConfigureNwcConnectionRequest {
    #[doc = r" Registered NWC sync connection."]
    pub connection_id: ConnectionId,
    #[doc = r" The `nostr+walletconnect://` pairing string, which carries the client secret."]
    pub pairing: String,
}

impl ConfigureNwcConnectionRequest {
    #[doc = r" Builds a pairing-string replacement request for an NWC connection."]
    #[must_use]
    pub fn new(connection_id: ConnectionId, pairing: impl Into<String>) -> Self {
        Self {
            connection_id,
            pairing: pairing.into(),
        }
    }
}

impl fmt::Debug for ConfigureNwcConnectionRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ConfigureNwcConnectionRequest")
            .field("connection_id", &self.connection_id)
            .finish_non_exhaustive()
    }
}

#[doc = r" Wallet-service list traversal coverage; list pages never prove complete history."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NwcHistoryCoverage {
    #[doc = r" Finite traversal resumed from the stored `created_at` cursor."]
    Partial,
}

#[doc = r" Safe current NWC state without endpoint, keys, payloads, or credential data."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct NwcSyncStatus {
    #[doc = r" Current connection generation."]
    pub connection_generation: Generation,
    #[doc = r" Current configuration revision."]
    pub configuration_revision: Revision,
    #[doc = r" Unix second the next list request starts from, once a traversal stored one."]
    pub cursor_created_at: Option<u64>,
    #[doc = r" Bitcoin network the wallet reported on its last sync; `None` before the first sync."]
    pub network: Option<clams_source::BitcoinNetwork>,
    #[doc = r" Number of archived transactions."]
    pub transactions: u64,
    #[doc = r" Explicitly partial list coverage."]
    pub coverage: NwcHistoryCoverage,
}

impl NwcSyncStatus {
    #[doc = r" Whether any traversal has stored a cursor for this connection."]
    #[must_use]
    pub const fn is_synced(&self) -> bool {
        self.cursor_created_at.is_some()
    }
}

pub(super) struct Traversal {
    pub(super) previous: Option<NwcCursor>,
    pub(super) from: u64,
    pub(super) until: u64,
    pub(super) skip: u64,
    pub(super) newest: Option<u64>,
}

#[doc = r" Synchronous NWC session with one private runtime and runtime-only credential."]
pub struct NwcSyncSession {
    pub(super) proxy: Option<clams_source::proxy::TorProxy>,
    pub(super) state: ValidatedNwcState,
    pub(super) credential: clams_nwc::NwcCredential,
    pub(super) relay_settings: clams_nwc::relay::RelaySettings,
    pub(super) runtime: tokio::runtime::Runtime,
    pub(super) relay: Option<Box<clams_nwc::relay::NwcRelaySession>>,
    pub(super) traversal: Option<Traversal>,
    pub(super) finished: bool,
    pub(super) full: Option<crate::connections::full_resync::FullResync>,
}

impl fmt::Debug for NwcSyncSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NwcSyncSession(<redacted>)")
    }
}

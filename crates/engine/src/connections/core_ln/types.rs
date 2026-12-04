#![doc = "Core Lightning connection request types, including credential-free configuration replacement."]

use super::ValidatedCoreLnState;
use crate::connections::node_connection::NodeSyncCompletion;
use clams_ledger::ConnectionId;
use clams_ledger::{Generation, Revision};
use clams_source::Timestamp;
use clams_storage_sqlite::api::catalogue::CoreLnConnectionConfiguration;
use serde::Serialize;
use std::fmt;

#[doc = r" Exact credential-free replacement of one registered Core Lightning configuration."]
#[non_exhaustive]
#[derive(Clone)]
pub struct ConfigureCoreLnConnectionRequest {
    #[doc = r" Registered Core Lightning sync connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Complete node, network, endpoint and operational bounds."]
    pub configuration: CoreLnConnectionConfiguration,
}

impl ConfigureCoreLnConnectionRequest {
    #[doc = r" Builds a credential-free configuration replacement request."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        configuration: CoreLnConnectionConfiguration,
    ) -> Self {
        Self {
            connection_id,
            configuration,
        }
    }
}

#[doc = r" Explicit completion facts used only when the pending work is a local seal."]
pub type CoreLnSyncCompletion = NodeSyncCompletion;

#[doc = r" Safe outcome of at most one bounded Core Lightning request or local transition."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CoreLnSyncProgress {
    #[doc = r" Work advanced; additional durable work remains."]
    Advanced,
    #[doc = r" The finite traversal ended without establishing complete history."]
    TraversedPartial,
    #[doc = r" A transport or non-success response is retained; an explicit retry may fetch again."]
    RetryableFailure,
    #[doc = r" Cancellation was observed at a safe step boundary."]
    Cancelled,
}

#[doc = r" Safe current state without node identity, endpoint, response contents or credentials."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CoreLnSyncStatus {
    #[doc = r" Current connection generation."]
    pub connection_generation: Generation,
    #[doc = r" Current configuration revision."]
    pub configuration_revision: Revision,
    #[doc = r" Archive revision, advanced by every stored checkpoint."]
    pub data_revision: u64,
    #[doc = r" Completion time of the latest sync that reached the end of every stream."]
    pub last_sync: Option<Timestamp>,
    #[doc = r" Positive native channel-movement created position, absent before its first accepted page."]
    pub channel_movement_cursor: Option<u64>,
    #[doc = r" Positive native chain-movement created position, absent before its first accepted page."]
    pub chain_movement_cursor: Option<u64>,
    #[doc = r" Positive native invoice update position, absent before its first accepted page."]
    pub invoice_cursor: Option<u64>,
    #[doc = r" Positive native forward update position, absent before its first accepted page."]
    pub forward_cursor: Option<u64>,
    #[doc = r" Positive native payment update position, absent before its first accepted page."]
    pub payment_cursor: Option<u64>,
}

#[doc = r" Synchronous client pinned to one configuration and explicitly selected run."]
#[doc = r""]
#[doc = r" Opening performs no requests. `start` may bind a fresh run; `step` never silently"]
#[doc = r" switches to a replacement run. Credentials have no serialization or raw accessor."]
pub struct CoreLnSyncSession {
    pub(super) state: ValidatedCoreLnState,
    pub(super) client: CoreLnTransportClient,
    pub(super) progress: Box<super::sync::Progress>,
}

pub(super) enum CoreLnTransportClient {
    Rest(Box<clams_cln::Client>),
    Commando(Box<clams_cln::CommandoClient>),
}

impl fmt::Debug for CoreLnSyncSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CoreLnSyncSession(<redacted>)")
    }
}

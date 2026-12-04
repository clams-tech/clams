#![doc = "LND connection request types, including credential-free configuration replacement."]

use super::ValidatedLndState;
use crate::connections::node_connection::NodeSyncCompletion;
use clams_ledger::ConnectionId;
use clams_ledger::{Generation, Revision};
use clams_source::Timestamp;
use clams_storage_sqlite::api::catalogue::LndConnectionConfiguration;
use serde::Serialize;
use std::fmt;

#[doc = r" Exact credential-free replacement of one registered LND configuration."]
#[non_exhaustive]
#[derive(Clone)]
pub struct ConfigureLndConnectionRequest {
    #[doc = r" Registered LND sync connection."]
    pub connection_id: ConnectionId,
    #[doc = r" Complete node, network, endpoint and operational bounds."]
    pub configuration: LndConnectionConfiguration,
}

impl ConfigureLndConnectionRequest {
    #[doc = r" Builds a credential-free configuration replacement request."]
    #[must_use]
    pub const fn new(
        connection_id: ConnectionId,
        configuration: LndConnectionConfiguration,
    ) -> Self {
        Self {
            connection_id,
            configuration,
        }
    }
}

#[doc = r" Completion time the caller recognized for a traversal."]
pub type LndSyncCompletion = NodeSyncCompletion;

#[doc = r" Safe outcome of at most one bounded LND request or checkpoint."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LndSyncProgress {
    #[doc = r" Work advanced; additional work remains."]
    Advanced,
    #[doc = r" Every selected stream was traversed to its end."]
    TraversedPartial,
    #[doc = r" A transport or non-success response ended the step; a later sync resumes from the cursors."]
    RetryableFailure,
    #[doc = r" Cancellation was observed at a safe step boundary."]
    Cancelled,
}

#[doc = r" Safe current state without node identity, endpoint, response contents or credentials."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct LndSyncStatus {
    #[doc = r" Current connection generation."]
    pub connection_generation: Generation,
    #[doc = r" Current configuration revision."]
    pub configuration_revision: Revision,
    #[doc = r" Archive revision, advanced by every stored checkpoint."]
    pub data_revision: u64,
    #[doc = r" Time of the latest completed traversal."]
    pub last_sync: Option<Timestamp>,
    #[doc = r" Invoice add-index offset, absent before the first stored page."]
    pub invoice_offset: Option<u64>,
    #[doc = r" Payment index offset, absent before the first stored page."]
    pub payment_offset: Option<u64>,
    #[doc = r" Forwarding stream position, absent before the first stored page."]
    pub forward_cursor: Option<clams_source::lnd_rest::ForwardPageCursor>,
}

#[doc = r" Blocking transport pinned to one configuration and"]
#[doc = r" explicitly selected run."]
#[doc = r""]
#[doc = r" The exact durable settings select one transport at session open. The gRPC"]
#[doc = r" arm is driven from the synchronous `step` on the session's bounded"]
#[doc = r" current-thread runtime; every fetch is bounded by the configured transport"]
#[doc = r" deadline, so the blocking call can never outlive it, and it never falls"]
#[doc = r" back to the REST client."]
pub(crate) enum LndSyncClient {
    #[doc = r" Bounded REST JSON transport."]
    Rest(clams_lnd::Client),
    #[doc = r" Bounded direct-gRPC protobuf transport over authenticated TLS."]
    Grpc {
        client: clams_lnd::grpc::GrpcClient,
        runtime: tokio::runtime::Runtime,
    },
    #[doc = r" Bounded LNC Noise mailbox transport with handshake-bound macaroon authority."]
    Lnc {
        client: Box<clams_lnd::grpc::LncGrpcClient>,
        runtime: tokio::runtime::Runtime,
    },
}

#[doc = r" Synchronous client pinned to one configuration and explicitly selected run."]
#[doc = r""]
#[doc = r" Opening performs no requests. `start` may bind a fresh run; `step` never silently"]
#[doc = r" switches to a replacement run. Credentials have no serialization or raw accessor."]
pub struct LndSyncSession {
    pub(super) state: ValidatedLndState,
    pub(super) client: LndSyncClient,
    pub(super) progress: Box<super::sync::Progress>,
}

impl fmt::Debug for LndSyncSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LndSyncSession(<redacted>)")
    }
}

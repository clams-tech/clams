#![doc = "Connection sync outcome types: status, disposition, rows and errors."]

use super::{
    ConnectionSyncFamilyDetail, evidence_reason::SyncEvidenceReason,
    plugin_failure::PluginSyncFailure, provider_reason::SyncProviderReason,
    request_reason::SyncRequestReason,
};
use crate::connections::SyncStop;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use serde::{Serialize, Serializer, ser::SerializeStruct};
use std::fmt;
use thiserror::Error;

#[doc = "Per-source operational outcome after one generic connection-sync invocation.\n"]
#[doc = "Source coverage belongs to `journals process`, not to sync.\n"]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionSyncStatus {
    #[doc = "The connection supports import and has no provider sync operation.\n"]
    ImportRequired,
    #[doc = "The connection has no provider-sync configuration.\n"]
    Unconfigured,
    #[doc = "The requested bounded operation completed.\n"]
    Completed,
    #[doc = "Retained work advanced during the requested operation.\n"]
    AdvancedPartial,
    #[doc = "Evidence or an owning outcome requires user review.\n"]
    NeedsReview,
    #[doc = "A provider, evidence, or storage failure stopped this source.\n"]
    Failed,
    #[doc = "Cancellation or the wall-time deadline limited work.\n"]
    Limited,
    #[doc = "The source's owning driver was not entered during this invocation.\n"]
    NotAttempted,
}

#[doc = "What a full resync's pass did to one connection's archive.\n"]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FullPassOutcome {
    #[doc = "The checkpoint that finishes the pass committed: rows the provider no longer returned were removed and the pass's cursors were stored. Work after it, such as LND's chain fill, may still fail.\n"]
    Complete,
    #[doc = "The pass stopped before its finishing checkpoint: nothing was removed and the stored cursors are unchanged.\n"]
    Incomplete,
}

#[doc = "Aggregate disposition for all selected connection rows.\n"]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionSyncDisposition {
    #[doc = "The caller's shared execution was cancelled.\n"]
    Cancelled,
    #[doc = "Some selected sources completed or advanced while at least one other failed.\n"]
    Partial,
    #[doc = "At least one selected source failed and no selected source succeeded.\n"]
    Failed,
    #[doc = "At least one selected source requires review.\n"]
    NeedsReview,
    #[doc = "The invocation stopped at the wall-time bound, by request, or at an import-only outcome.\n"]
    Limited,
    #[doc = "Every selected source finished its requested bounded work.\n"]
    Completed,
}

#[doc = "One canonical, bounded, secret-free row from a generic sync invocation.\n"]
#[non_exhaustive]
pub struct ConnectionSyncRow {
    #[doc = "Selected connection identity.\n"]
    pub connection_id: ConnectionId,
    #[doc = "Immutable connection family.\n"]
    pub kind: ConnectionKind,
    #[doc = "Truthful outcome of this connection's requested work.\n"]
    pub status: ConnectionSyncStatus,
    #[doc = "The connection's archive revision after this sync, advanced by every stored checkpoint.\n"]
    pub data_revision: Option<u64>,
    #[doc = "First actual stop reported by the owning execution.\n"]
    pub stop: Option<SyncStop>,
    #[doc = "Closed safe error code, without provider or storage details. JSON also carries the request\n"]
    #[doc = "rejection's own code as `error_reason`, or null.\n"]
    pub error_code: Option<ConnectionSyncError>,
    #[doc = "The outcome of a full resync's pass, or `None` for a resuming sync or a connection without\n"]
    #[doc = "provider sync.\n"]
    pub full_pass: Option<FullPassOutcome>,
    #[doc = "Typed family state used by existing adapters and omitted from JSON.\n"]
    pub family_detail: Option<ConnectionSyncFamilyDetail>,
}

impl Serialize for ConnectionSyncRow {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let error_detail = self
            .error_code
            .and_then(ConnectionSyncError::detail)
            .or_else(|| self.family_detail.as_ref()?.failure().map(str::to_owned));
        let error_reason = self.error_code.and_then(ConnectionSyncError::reason_code);
        let field_count = if error_detail.is_some() { 9 } else { 8 };
        let mut row = serializer.serialize_struct("ConnectionSyncRow", field_count)?;
        row.serialize_field("connection_id", &self.connection_id.to_string())?;
        row.serialize_field("kind", &self.kind)?;
        row.serialize_field("status", &self.status)?;
        row.serialize_field("data_revision", &self.data_revision)?;
        row.serialize_field("stop", &self.stop)?;
        row.serialize_field("error_code", &self.error_code)?;
        row.serialize_field("error_reason", &error_reason)?;
        if let Some(detail) = error_detail {
            row.serialize_field("error_detail", &detail)?;
        }
        row.serialize_field("full_pass", &self.full_pass)?;
        row.end()
    }
}

#[doc = "Ordered outcomes for one invocation.\n"]
#[non_exhaustive]
#[derive(Serialize)]
pub struct ConnectionSyncSummary {
    #[doc = "Number of active connections selected by this request.\n"]
    pub selected: usize,
    #[doc = "Aggregate outcome respecting cancellation, failure, review and limit priority.\n"]
    pub disposition: ConnectionSyncDisposition,
    #[doc = "Per-connection rows in canonical connection identity order.\n"]
    pub rows: Vec<ConnectionSyncRow>,
}

#[doc = "A sanitized read-only credential rejection from one Lightning provider.\n"]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum SyncCredentialAuthorityError {
    #[doc = "LND permissions are write-capable or do not cover the selected profile.\n"]
    #[error(transparent)]
    Lnd(#[from] clams_lnd::LndAuthorityError),
    #[doc = "Core Lightning method restrictions are write-capable or block the selected profile.\n"]
    #[error(transparent)]
    CoreLn(#[from] clams_cln::ClnAuthorityError),
}

#[doc = "Closed, secret-free generic sync error code shared by Engine and CLI output.\n"]
#[doc = "It serializes as its stable `snake_case` code; a request rejection's reason has its own code.\n"]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConnectionSyncError {
    #[doc = "The selection, action, expected kind, or invocation bounds are invalid.\n"]
    InvalidRequest(SyncRequestReason),
    #[doc = "A saved credential or Bitcoin Core RPC cookie cannot be read, decoded or used.\n"]
    InvalidMaterial,
    #[doc = "A Lightning credential is not read-only or lacks methods required by its profile.\n"]
    CredentialAuthority(SyncCredentialAuthorityError),
    #[doc = "Stored connection configuration or authority is invalid.\n"]
    InvalidConfiguration,
    #[doc = "A selected connection changed after preflight.\n"]
    StaleSource,
    #[doc = "Retained work requires runtime access that is unavailable.\n"]
    RuntimeAccessRequired,
    #[doc = "A plugin connection has no saved credential; authorize it through its plugin first.\n"]
    AuthorizationRequired,
    #[doc = "A provider operation failed, at the named step when the family reports one.\n"]
    ProviderFailure(Option<SyncProviderReason>),
    #[doc = "The connection's on-chain source failed a request during a chain-source fetch;\n"]
    #[doc = "the retained run can be retried.\n"]
    OnchainSourceFailure,
    #[doc = "The provider's chain advanced or reorganized after the run began; start a new run.\n"]
    ChainChanged,
    #[doc = "Retained or returned evidence is invalid or cannot be resumed.\n"]
    InvalidEvidence(SyncEvidenceReason),
    #[doc = "A named local bound refused the work; retrying the same work cannot succeed.\n"]
    ResourceLimit {
        #[doc = "Stable bounded resource identifier.\n"]
        resource: &'static str,
        #[doc = "Maximum accepted value in the resource's unit.\n"]
        maximum: u64,
    },
    #[doc = "The connection's plugin could not sync it; the row's detail names the plugin and why.\n"]
    PluginFailure(PluginSyncFailure),
    #[doc = "A storage operation failed.\n"]
    Storage,
    #[doc = "An otherwise unclassified internal operation failed.\n"]
    Internal,
}

impl ConnectionSyncError {
    #[doc = "The stable `snake_case` code used in JSON output.\n"]
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidRequest(_) => "invalid_request",
            Self::InvalidMaterial | Self::CredentialAuthority(_) => "invalid_material",
            Self::InvalidConfiguration => "invalid_configuration",
            Self::StaleSource => "stale_source",
            Self::RuntimeAccessRequired => "runtime_access_required",
            Self::AuthorizationRequired => "authorization_required",
            Self::ProviderFailure(_) => "provider_failure",
            Self::OnchainSourceFailure => "onchain_source_failure",
            Self::ChainChanged => "chain_changed",
            Self::InvalidEvidence(_) => "invalid_evidence",
            Self::ResourceLimit { .. } => "resource_limit",
            Self::PluginFailure(_) => "plugin_failure",
            Self::Storage => "storage",
            Self::Internal => "internal",
        }
    }

    #[doc = "Whether the user cannot fix this failure by changing input, configuration or credentials:\n"]
    #[doc = "a provider, chain source, plugin, evidence, storage or internal failure worth reporting.\n"]
    #[must_use]
    pub const fn is_unexpected(self) -> bool {
        matches!(
            self,
            Self::ProviderFailure(_)
                | Self::OnchainSourceFailure
                | Self::InvalidEvidence(_)
                | Self::PluginFailure(_)
                | Self::Storage
                | Self::Internal
        )
    }

    #[doc = "The request rejection reason, when this error rejects the request itself.\n"]
    #[must_use]
    pub const fn request_reason(self) -> Option<SyncRequestReason> {
        if let Self::InvalidRequest(reason) = self {
            Some(reason)
        } else {
            None
        }
    }

    #[doc = "The machine-readable reason under this error's code: the request rejection's or the plugin\n"]
    #[doc = "failure's own code.\n"]
    #[must_use]
    pub const fn reason_code(self) -> Option<&'static str> {
        match self {
            Self::InvalidRequest(reason) => Some(reason.code()),
            Self::PluginFailure(failure) => Some(failure.code()),
            Self::InvalidMaterial
            | Self::CredentialAuthority(_)
            | Self::InvalidConfiguration
            | Self::StaleSource
            | Self::RuntimeAccessRequired
            | Self::AuthorizationRequired
            | Self::ProviderFailure(_)
            | Self::OnchainSourceFailure
            | Self::ChainChanged
            | Self::InvalidEvidence(_)
            | Self::ResourceLimit { .. }
            | Self::Storage
            | Self::Internal => None,
        }
    }

    #[doc = "The sanitized provider-specific credential rejection, when present.\n"]
    #[must_use]
    pub const fn credential_authority(self) -> Option<SyncCredentialAuthorityError> {
        if let Self::CredentialAuthority(error) = self {
            Some(error)
        } else {
            None
        }
    }

    #[doc = "Safe text for a credential rejection or provider failure.\n"]
    #[must_use]
    pub fn detail(self) -> Option<String> {
        match self {
            Self::CredentialAuthority(error) => Some(error.to_string()),
            Self::ProviderFailure(reason) => reason.map(|reason| reason.to_string()),
            Self::InvalidRequest(_)
            | Self::InvalidMaterial
            | Self::InvalidConfiguration
            | Self::StaleSource
            | Self::RuntimeAccessRequired
            | Self::AuthorizationRequired
            | Self::OnchainSourceFailure
            | Self::ChainChanged
            | Self::InvalidEvidence(_)
            | Self::ResourceLimit { .. }
            | Self::PluginFailure(_)
            | Self::Storage
            | Self::Internal => None,
        }
    }

    const fn simple_message(self) -> Option<&'static str> {
        match self {
            Self::InvalidMaterial => Some("connection sync material is invalid"),
            Self::InvalidConfiguration => Some("connection sync configuration is invalid"),
            Self::StaleSource => Some("connection sync source changed"),
            Self::RuntimeAccessRequired => {
                Some("connection sync has no saved credentials; save its credential files")
            }
            Self::AuthorizationRequired => Some("plugin connection is not authorized"),
            Self::ProviderFailure(_) => Some("connection sync provider operation failed"),
            Self::OnchainSourceFailure => Some("connection sync on-chain source request failed"),
            Self::ChainChanged => {
                Some("provider chain changed since this run began; perform a full resync")
            }
            Self::Storage => Some("connection sync storage operation failed"),
            Self::Internal => Some("connection sync could not complete"),
            Self::InvalidRequest(_)
            | Self::CredentialAuthority(_)
            | Self::InvalidEvidence(_)
            | Self::ResourceLimit { .. }
            | Self::PluginFailure(_) => None,
        }
    }
}

impl Serialize for ConnectionSyncError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.code())
    }
}

impl ConnectionSyncError {
    #[doc = "Displays this error, naming the onchain source its request reason names by `source_label`.\n"]
    #[must_use]
    pub fn with_source_label(self, source_label: String) -> LabeledSyncError {
        LabeledSyncError {
            error: self,
            source_label,
        }
    }

    fn write(self, formatter: &mut fmt::Formatter<'_>, source_label: Option<&str>) -> fmt::Result {
        if let Some(message) = self.simple_message() {
            return formatter.write_str(message);
        }
        match self {
            Self::InvalidRequest(reason) => {
                formatter.write_str("connection sync request is invalid: ")?;
                reason.write(formatter, source_label)
            }
            Self::CredentialAuthority(error) => fmt::Display::fmt(&error, formatter),
            Self::InvalidEvidence(reason) => {
                write!(formatter, "connection sync evidence is invalid: {reason}")
            }
            Self::PluginFailure(failure) => write!(formatter, "connection sync failed: {failure}"),
            Self::ResourceLimit { resource, maximum } => {
                write!(
                    formatter,
                    "connection sync reached the {resource} limit of {maximum}; retrying cannot succeed"
                )
            }
            Self::InvalidMaterial
            | Self::InvalidConfiguration
            | Self::StaleSource
            | Self::RuntimeAccessRequired
            | Self::AuthorizationRequired
            | Self::ProviderFailure(_)
            | Self::OnchainSourceFailure
            | Self::ChainChanged
            | Self::Storage
            | Self::Internal => formatter.write_str("connection sync could not complete"),
        }
    }
}

impl fmt::Display for ConnectionSyncError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write(formatter, None)
    }
}

#[doc = "A sync error whose message names its onchain source by label as well as UUID.\n"]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LabeledSyncError {
    error: ConnectionSyncError,
    source_label: String,
}

impl fmt::Display for LabeledSyncError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.write(formatter, Some(&self.source_label))
    }
}

impl std::error::Error for LabeledSyncError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        std::error::Error::source(&self.error)
    }
}

impl std::error::Error for ConnectionSyncError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::ProviderFailure(Some(reason)) = self {
            Some(reason)
        } else {
            None
        }
    }
}

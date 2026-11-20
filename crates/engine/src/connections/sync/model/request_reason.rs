#![doc = "`SyncRequestReason`: closed secret-free reasons a sync request was rejected before any effect."]

use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_storage_sqlite::api::ConnectionKind;
use std::fmt;

#[doc = "Closed, secret-free reason a connection sync request was rejected before any effect.\n"]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyncRequestReason {
    #[doc = "The selection is neither one connection UUID nor all active connections.\n"]
    InvalidSelection,
    #[doc = "The selected connection does not exist.\n"]
    ConnectionNotFound,
    #[doc = "The selected connection is being deleted.\n"]
    ConnectionInactive,
    #[doc = "The selected connection has no saved sync configuration.\n"]
    ConnectionNotConfigured {
        #[doc = "Kind whose configure command saves the configuration.\n"]
        kind: ConnectionKind,
        #[doc = "The registered connection to configure."]
        connection_id: ConnectionId,
    },
    #[doc = "The configured Liquid wallet has no managed viewing material."]
    LiquidViewingMissing,
    #[doc = "The Liquid source's network is neither Liquid mainnet nor testnet and the settings name no policy asset."]
    LiquidPolicyAssetUnknown,
    #[doc = "The Liquid source's block 0 is not the genesis of the connection's synced history."]
    LiquidNetworkMismatch {
        #[doc = "The configured Liquid onchain source."]
        source_id: OnchainSourceId,
        #[doc = "Genesis the source serves."]
        served: elements::BlockHash,
        #[doc = "Genesis stored at the connection's first sync."]
        stored: elements::BlockHash,
    },
    #[doc = "The connection kind has no provider sync operation.\n"]
    UnsupportedKind,
    #[doc = "The caller's sync execution already has an active source.\n"]
    ExecutionInUse,
    #[doc = "The invocation time precedes the Unix epoch.\n"]
    InvocationTime,
}

impl SyncRequestReason {
    #[doc = "The stable machine-readable code for this reason.\n"]
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::InvalidSelection => "invalid_selection",
            Self::ConnectionNotFound => "connection_not_found",
            Self::ConnectionInactive => "connection_inactive",
            Self::ConnectionNotConfigured { .. } => "connection_not_configured",
            Self::LiquidViewingMissing => "liquid_viewing_missing",
            Self::LiquidPolicyAssetUnknown => "liquid_policy_asset_unknown",
            Self::LiquidNetworkMismatch { .. } => "liquid_network_mismatch",
            Self::UnsupportedKind => "unsupported_kind",
            Self::ExecutionInUse => "execution_in_use",
            Self::InvocationTime => "invocation_time",
        }
    }

    #[doc = "The onchain source this reason names, when it names one.\n"]
    #[must_use]
    pub const fn onchain_source(self) -> Option<OnchainSourceId> {
        if let Self::LiquidNetworkMismatch { source_id, .. } = self {
            Some(source_id)
        } else {
            None
        }
    }

    #[doc = "Writes this reason, naming its onchain source as `\"label\" (UUID)` when `source_label` is known.\n"]
    pub(super) fn write(
        self,
        formatter: &mut fmt::Formatter<'_>,
        source_label: Option<&str>,
    ) -> fmt::Result {
        let message = match self {
            Self::ConnectionNotConfigured {
                kind,
                connection_id,
            } => {
                let input = if kind == ConnectionKind::Nwc {
                    "--pairing-file FILE"
                } else {
                    "--config FILE"
                };
                return write!(
                    formatter,
                    "the {0} connection is not configured; run clams-cli config connection add {0} for inputs, then clams-cli connection configure --connection {connection_id} {input}",
                    kind.as_str()
                );
            }
            Self::LiquidNetworkMismatch {
                source_id,
                served,
                stored,
            } => {
                match source_label {
                    Some(label) => write!(formatter, "onchain source \"{label}\" ({source_id})")?,
                    None => write!(formatter, "onchain source {source_id}")?,
                }
                return write!(
                    formatter,
                    " serves a different Liquid network (genesis {served}) than this connection's synced history (genesis {stored}); configure a source on the same network, or delete and re-add the connection to switch networks"
                );
            }
            Self::InvalidSelection => "select exactly one connection or all active connections",
            Self::ConnectionNotFound => "the selected connection does not exist",
            Self::ConnectionInactive => "the selected connection is not active",
            Self::UnsupportedKind => "the connection kind has no provider sync",
            Self::LiquidViewingMissing => {
                "Liquid viewing material is missing; run connection configure with the wallet confidential descriptors"
            }
            Self::LiquidPolicyAssetUnknown => {
                "the Liquid source is not Liquid mainnet or testnet, so its policy asset is unknown; add policy_asset to the configuration and run connection configure again"
            }
            Self::ExecutionInUse => "the sync execution already has an active source",
            Self::InvocationTime => "the invocation time precedes the Unix epoch",
        };
        formatter.write_str(message)
    }
}

impl fmt::Display for SyncRequestReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write(formatter, None)
    }
}

impl std::error::Error for SyncRequestReason {}

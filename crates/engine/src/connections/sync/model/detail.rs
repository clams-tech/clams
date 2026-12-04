#![doc = "Closed typed family detail of a connection sync row."]

use crate::connections::{NativeSyncProgress, NwcSyncStatus, PhoenixdSyncStatus, PluginSyncStats};
use clams_journal::plugin::PluginId;

#[doc = "Closed typed state used by legacy family adapters and omitted from generic JSON.\n"]
#[non_exhaustive]
pub enum ConnectionSyncFamilyDetail {
    #[doc = "Result of one archive-backed Electrum sync of an xpub, descriptor or Address connection.\n"]
    Archive {
        #[doc = "What the sync did and what it committed.\n"]
        outcome: crate::connections::chain_sync::ChainSyncOutcome,
    },
    #[doc = "Result of one archive-backed Core Lightning sync.\n"]
    CoreLnArchive {
        #[doc = "What the sync committed into the archive.\n"]
        stats: crate::connections::CoreLnSyncStats,
        #[doc = "Whether every selected stream was traversed to its end.\n"]
        completed: bool,
    },
    #[doc = "Result of one archive-backed LND sync and optional actual native hydration receipt.\n"]
    LndArchive {
        #[doc = "What the sync committed into the archive.\n"]
        stats: crate::connections::LndSyncStats,
        #[doc = "Whether every selected stream was traversed to its end.\n"]
        completed: bool,
        #[doc = "Chain transactions the node's channel rows named and the sync fetched, when a chain source is configured.\n"]
        chain_fill: Option<crate::connections::lnd::chain_fill::LndChainFill>,
    },
    #[doc = "Current NWC status and last actual step result.\n"]
    Nwc {
        #[doc = "Safe owning NWC status.\n"]
        status: NwcSyncStatus,
        #[doc = "Last actual NWC operation result, when one was returned.\n"]
        progress: Option<NativeSyncProgress>,
    },
    #[doc = "Current Phoenixd status and last actual step result.\n"]
    Phoenixd {
        #[doc = "Safe owning Phoenixd status.\n"]
        status: PhoenixdSyncStatus,
        #[doc = "Last actual Phoenixd operation result, when one was returned.\n"]
        progress: Option<NativeSyncProgress>,
    },
    #[doc = "Result of one plugin connection's sync through its installed plugin.\n"]
    Plugin {
        #[doc = "The plugin the connection syncs through.\n"]
        plugin: PluginId,
        #[doc = "What the sync re-mapped and committed, up to where it stopped.\n"]
        stats: PluginSyncStats,
        #[doc = "Why the sync failed, naming the plugin, with the connection's credential removed.\n"]
        failure: Option<String>,
    },
}

impl ConnectionSyncFamilyDetail {
    #[doc = "The family's own failure text, when its sync failed with one.\n"]
    #[must_use]
    pub fn failure(&self) -> Option<&str> {
        match self {
            Self::Plugin { failure, .. } => failure.as_deref(),
            Self::Archive { .. }
            | Self::CoreLnArchive { .. }
            | Self::LndArchive { .. }
            | Self::Nwc { .. }
            | Self::Phoenixd { .. } => None,
        }
    }
}

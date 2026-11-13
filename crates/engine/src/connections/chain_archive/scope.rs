#![doc = "A chain archive's scope: its identity, ownership rule, history and channel coverage."]

use bitcoin::Network;
use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord, CoverageInput};
use clams_ledger::ConnectionId;
use clams_source::{OriginalPayload, RecordEncoding};
use clams_storage_sqlite::Coverage;

#[doc = "Which watched scripts the connection's owner asserts to own."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum OwnershipRule {
    #[doc = "Derived scripts the provider reported history for."]
    ScriptsWithHistory,
    #[doc = "Every configured script."]
    EveryScript,
}

#[doc = "Whether the archive scope may claim a complete transaction history."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HistoryCoverage {
    #[doc = "The scan reached its natural end."]
    Complete,
    #[doc = "The archive makes no completeness claim."]
    Unasserted,
}

impl HistoryCoverage {
    #[doc = "The completeness claim a stored scan frontier's coverage allows."]
    pub(crate) fn of(coverage: Coverage) -> Self {
        if coverage == Coverage::Complete {
            Self::Complete
        } else {
            Self::Unasserted
        }
    }
}

#[doc = "Identity and policy a chain-archive reader needs besides the archive rows."]
#[derive(Clone, Debug)]
pub(crate) struct ChainArchiveScope {
    pub(crate) connection_id: ConnectionId,
    pub(crate) owned_connection: ConnectionId,
    pub(crate) network: Network,
    pub(crate) wallet_feed: String,
    pub(crate) provider: String,
    pub(crate) ownership: OwnershipRule,
    pub(crate) coverage: HistoryCoverage,
}

impl ChainArchiveScope {
    #[doc = "The scope of `connection_id`'s own archive, with its evidence-source labels derived from it."]
    #[doc = ""]
    #[doc = "The wallet feed and provider labels are fixed roles scoped by the connection, so they are"]
    #[doc = "distinct, unique to the connection and stable across reconfiguration."]
    pub(crate) fn new(
        connection_id: ConnectionId,
        network: Network,
        ownership: OwnershipRule,
        coverage: HistoryCoverage,
    ) -> Self {
        Self {
            connection_id,
            owned_connection: connection_id,
            network,
            wallet_feed: format!("chain-wallet-feed:{connection_id}"),
            provider: format!("chain-provider:{connection_id}"),
            ownership,
            coverage,
        }
    }

    #[doc = "Stable identifier naming this connection's archive inside evidence references."]
    pub(crate) fn archive_id(&self) -> String {
        self.connection_id.to_string()
    }

    #[doc = "The complete channel-coverage assertion of this archive's scan."]
    #[doc = ""]
    #[doc = "Xpub, descriptor and Address scans enumerate no channels, so each asserts complete"]
    #[doc = "channel-index coverage for its wallet feed."]
    pub(crate) fn channel_coverage(&self) -> BitcoinArchiveRecord {
        BitcoinArchiveRecord::ChannelCoverage(CoverageInput {
            complete: true,
            evidence: ArchiveEvidence {
                source: self.wallet_feed.clone(),
                record: format!("wallet-scan:{}:channel-coverage", self.archive_id()),
            },
            payload: OriginalPayload::new(br#"{"complete":true}"#.to_vec(), RecordEncoding::Json),
        })
    }
}

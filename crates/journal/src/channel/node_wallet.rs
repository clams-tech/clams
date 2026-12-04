#![doc = "Funding time reported by a node connection."]
use clams_ledger::{ConnectionId, Timestamp};
use thiserror::Error;

#[doc = r" A node-reported transaction timestamp used only by node-wallet channel"]
#[doc = r" funding planning."]
#[doc = r""]
#[doc = r" This value is deliberately separate from Bitcoin's active-chain"]
#[doc = r" [`crate::bitcoin::Confirmation`] and its block timestamp. Callers retain the"]
#[doc = r" node's block metadata and confirmation count in their source audit."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeWalletFundingTime {
    #[doc = r" Connection that supplied the node-reported transaction record."]
    source_connection: ConnectionId,
    #[doc = r" Transaction timestamp reported by that node."]
    transaction_timestamp: Timestamp,
}

impl NodeWalletFundingTime {
    #[doc = r" Creates node-wallet funding time after checking a positive Unix time."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`NodeWalletFundingTimeError::NonPositiveTimestamp`] when the"]
    #[doc = r" timestamp is at or before the Unix epoch."]
    pub const fn try_new(
        source_connection: ConnectionId,
        transaction_timestamp: Timestamp,
    ) -> Result<Self, NodeWalletFundingTimeError> {
        if transaction_timestamp.timestamp() <= 0 {
            return Err(NodeWalletFundingTimeError::NonPositiveTimestamp);
        }
        Ok(Self {
            source_connection,
            transaction_timestamp,
        })
    }

    #[doc = r" Returns the source connection that supplied the node-reported record."]
    #[must_use]
    pub const fn source_connection(self) -> ConnectionId {
        self.source_connection
    }

    #[doc = r" Returns the node-reported transaction timestamp."]
    #[must_use]
    pub const fn transaction_timestamp(self) -> Timestamp {
        self.transaction_timestamp
    }
}

#[doc = r" Invalid node-wallet time evidence."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum NodeWalletFundingTimeError {
    #[doc = r" A node-reported transaction timestamp was at or before the Unix epoch."]
    #[error("node-reported transaction timestamp must be after the Unix epoch")]
    NonPositiveTimestamp,
}

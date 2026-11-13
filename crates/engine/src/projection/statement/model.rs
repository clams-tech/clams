#![doc = "Statement policy model for managed statement archives."]

use clams_ledger::ConnectionId;

pub(super) enum Policy {
    River(crate::RiverStatementPolicy),
    Phoenix(crate::PhoenixStatementPolicy),
    Custom(Box<crate::CustomStatementPolicy>),
}

impl Policy {
    pub(super) fn network(&self) -> String {
        match self {
            Self::River(value) => value.context.network.to_string(),
            Self::Phoenix(value) => value.context.network.to_string(),
            Self::Custom(value) => value.context.network.to_string(),
        }
    }

    pub(super) fn wallet(&self) -> ConnectionId {
        match self {
            Self::River(value) => value.context.owned_connection,
            Self::Phoenix(value) => value.context.owned_connection,
            Self::Custom(value) => value.context.owned_connection,
        }
    }
}

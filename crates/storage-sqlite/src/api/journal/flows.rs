#![doc = "Typed storage contracts for directed transfer inputs and single-journal transfer counterparts."]

use clams_ledger::{Amount, AssetId, ConnectionId, EntrySide, JournalId};

#[doc = "How an internal transfer between owned connections was correlated in storage."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StoredTransferMechanism {
    #[doc = "Direct multi-connection Bitcoin or Liquid transfer journal."]
    Onchain,
    #[doc = "Paired Lightning clearing journals sharing a payment-hash unit."]
    Lightning,
    #[doc = "Paired statement or managed-balance clearing journals sharing a settlement link key."]
    Linked,
    #[doc = "Active user-asserted transfer link."]
    UserLink,
}

impl StoredTransferMechanism {
    #[doc = "Returns the stable lowercase wire name of this mechanism."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Onchain => "onchain",
            Self::Lightning => "lightning",
            Self::Linked => "linked",
            Self::UserLink => "user_link",
        }
    }
}

#[doc = "Correlation group key of a stored clearing posting."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StoredClearingGroup {
    #[doc = "Lightning payment-hash unit key."]
    Lightning(Vec<u8>),
    #[doc = "Statement or managed-balance settlement link key."]
    Linked(Vec<u8>),
    #[doc = "Active user transfer link UUID bytes."]
    UserLink([u8; 16]),
}

#[doc = "One non-excluded effective clearing posting read for flow pairing."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredClearingLeg {
    #[doc = "Transfer correlation key."]
    pub group: StoredClearingGroup,
    #[doc = "Connection owning the clearing posting."]
    pub connection_id: ConnectionId,
    #[doc = "Asset transferred."]
    pub asset_id: AssetId,
    #[doc = "Debit leaves the connection into clearing; credit enters from clearing."]
    pub side: EntrySide,
    #[doc = "Positive principal amount."]
    pub amount: Amount,
}

#[doc = "One owned-asset posting on a direct multi-connection transfer journal."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredDirectTransferPosting {
    #[doc = "Stable journal key grouping one transaction."]
    pub journal_key: i64,
    #[doc = "Connection owning the asset posting."]
    pub connection_id: ConnectionId,
    #[doc = "Asset transferred."]
    pub asset_id: AssetId,
    #[doc = "Credit departs the wallet; debit arrives at the wallet."]
    pub side: EntrySide,
    #[doc = "Positive posted amount."]
    pub amount: Amount,
}

#[doc = "Bounded transfer inputs loaded from one accepted journal generation window."]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlowTransferInputs {
    #[doc = "Non-excluded clearing postings with correlation groups."]
    pub clearing_legs: Vec<StoredClearingLeg>,
    #[doc = "Owned-asset postings on non-excluded multi-connection journals without clearing."]
    pub direct_postings: Vec<StoredDirectTransferPosting>,
}

#[doc = "One paired counterpart journal of a transfer leg."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TransferCounterpart {
    #[doc = "Counterpart journal ID."]
    pub journal_id: JournalId,
    #[doc = "Counterpart connection ID."]
    pub connection_id: ConnectionId,
    #[doc = "Mechanism that paired the journals."]
    pub mechanism: StoredTransferMechanism,
}

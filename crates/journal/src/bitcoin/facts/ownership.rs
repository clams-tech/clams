#![doc = "Ownership and ownership scope of Bitcoin inputs and outputs."]
use super::{BlockHash, ConnectionId, DateTime, FactsError, OutPoint, Utc};

#[doc = r" What is known about a value relative to an explicit wallet-ownership scope."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ownership {
    #[doc = r" The value belongs to the identified wallet connection."]
    Owned(ConnectionId),
    #[doc = r" The value belongs to no wallet in the complete supplied [`OwnershipScope`]."]
    #[doc = r""]
    #[doc = r" This requires exclusion across every connection in that scope. A single"]
    #[doc = r#" connector's "not mine" result does not establish this assertion when"#]
    #[doc = r" other connections remain unchecked; use [`Self::Unknown`] in that case."]
    OutsideScope,
    #[doc = r" Ownership has not been established across the complete supplied scope."]
    #[doc = r""]
    #[doc = r#" This includes source-local "not mine" evidence that does not exclude"#]
    #[doc = r" ownership by another connection. Reconciliation may enrich it to"]
    #[doc = r" [`Self::Owned`] or [`Self::OutsideScope`]."]
    Unknown,
}
#[doc = r" The complete set of wallet connections considered by an ownership assertion."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OwnershipScope {
    pub(super) connections: Vec<ConnectionId>,
}
impl OwnershipScope {
    #[doc = r" Creates a nonempty, duplicate-free ownership scope in canonical order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`FactsError`] when the scope is empty or repeats a connection."]
    pub fn try_new(mut connections: Vec<ConnectionId>) -> Result<Self, FactsError> {
        if connections.is_empty() {
            return Err(FactsError::EmptyOwnershipScope);
        }
        connections.sort_unstable();
        for (previous, current) in connections.iter().zip(connections.iter().skip(1)) {
            if previous == current {
                return Err(FactsError::DuplicateScopeConnection {
                    connection: *previous,
                });
            }
        }
        Ok(Self { connections })
    }

    #[doc = r" Returns the wallet connections whose ownership was checked."]
    #[must_use]
    pub fn connections(&self) -> &[ConnectionId] {
        &self.connections
    }

    #[doc = r" Returns whether this scope contains `connection`."]
    #[must_use]
    pub fn contains(&self, connection: ConnectionId) -> bool {
        self.connections.binary_search(&connection).is_ok()
    }
}
#[doc = r" A caller assertion that a transaction is confirmed on the active chain."]
#[doc = r""]
#[doc = r" This records evidence supplied by the caller. It performs no network access"]
#[doc = r" and does not independently verify the block, height, timestamp, or chain."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Confirmation {
    pub(super) block_hash: BlockHash,
    pub(super) height: u32,
    pub(super) timestamp: DateTime<Utc>,
}
impl Confirmation {
    #[doc = r" Creates a caller-supplied active-chain confirmation assertion."]
    #[must_use]
    pub const fn new(block_hash: BlockHash, height: u32, timestamp: DateTime<Utc>) -> Self {
        Self {
            block_hash,
            height,
            timestamp,
        }
    }

    #[doc = r" Returns the asserted active-chain block hash."]
    #[must_use]
    pub const fn block_hash(&self) -> BlockHash {
        self.block_hash
    }

    #[doc = r" Returns the asserted block height."]
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    #[doc = r" Returns the asserted block timestamp."]
    #[must_use]
    pub const fn timestamp(&self) -> DateTime<Utc> {
        self.timestamp
    }
}
#[doc = r" A proven non-ordinary use of a transaction input or output."]
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum SpecializedPurpose {
    #[doc = r" A channel funding output."]
    ChannelFunding,
    #[doc = r" A channel settlement or claim output."]
    ChannelClaim,
    #[doc = r" An HTLC output or spend."]
    ChannelHtlc,
    #[doc = r" An anchor output or spend."]
    ChannelAnchor,
}
impl SpecializedPurpose {
    #[doc = r" Returns the stable snake-case label."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChannelFunding => "channel_funding",
            Self::ChannelClaim => "channel_claim",
            Self::ChannelHtlc => "channel_htlc",
            Self::ChannelAnchor => "channel_anchor",
        }
    }
}
#[doc = r" The economic disposition of a transaction input."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InputPurpose {
    #[doc = r" The input is available to ordinary wallet accounting."]
    Ordinary,
    #[doc = r" The caller has not yet established whether the input is ordinary."]
    Unknown,
    #[doc = r" The input belongs to a specialized channel lifecycle."]
    Specialized(SpecializedPurpose),
}
#[doc = r" The economic disposition of a transaction output."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutputPurpose {
    #[doc = r" The output is available to ordinary wallet accounting."]
    Ordinary,
    #[doc = r" The caller has not yet established whether the output is ordinary."]
    Unknown,
    #[doc = r" A script output that is provably unspendable in its script context."]
    Burn,
    #[doc = r" The output belongs to a specialized channel lifecycle."]
    Specialized(SpecializedPurpose),
}
#[doc = r" Evidence about one transaction input's previous output."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InputFact {
    pub(super) previous_output: OutPoint,
    pub(super) amount_sats: Option<u64>,
    pub(super) ownership: Ownership,
    pub(super) purpose: InputPurpose,
}
impl InputFact {
    #[doc = r" Creates low-level caller-asserted ordinary input evidence."]
    #[doc = r""]
    #[doc = r" Prefer [`crate::bitcoin::PrevoutEvidence::try_new`] and"]
    #[doc = r" [`crate::bitcoin::TransactionObservation::from_transaction`]. This constructor cannot"]
    #[doc = r" prove the amount against a previous transaction."]
    #[must_use]
    pub const fn new(
        previous_output: OutPoint,
        amount_sats: Option<u64>,
        ownership: Ownership,
    ) -> Self {
        Self {
            previous_output,
            amount_sats,
            ownership,
            purpose: InputPurpose::Ordinary,
        }
    }

    #[doc = r" Creates low-level caller-asserted input evidence with an explicit purpose."]
    #[must_use]
    pub const fn with_purpose(
        previous_output: OutPoint,
        amount_sats: Option<u64>,
        ownership: Ownership,
        purpose: InputPurpose,
    ) -> Self {
        Self {
            previous_output,
            amount_sats,
            ownership,
            purpose,
        }
    }

    pub(super) const fn bound(
        previous_output: OutPoint,
        amount_sats: u64,
        ownership: Ownership,
        purpose: InputPurpose,
    ) -> Self {
        Self::with_evidence(previous_output, Some(amount_sats), ownership, purpose)
    }

    pub(in super::super) const fn with_evidence(
        previous_output: OutPoint,
        amount_sats: Option<u64>,
        ownership: Ownership,
        purpose: InputPurpose,
    ) -> Self {
        Self {
            previous_output,
            amount_sats,
            ownership,
            purpose,
        }
    }

    #[doc = r" Returns the previous output spent by this input."]
    #[must_use]
    pub const fn previous_output(&self) -> OutPoint {
        self.previous_output
    }

    #[doc = r" Returns the known previous-output value in satoshis, if available."]
    #[must_use]
    pub const fn amount_sats(&self) -> Option<u64> {
        self.amount_sats
    }

    #[doc = r" Returns the ownership evidence."]
    #[must_use]
    pub const fn ownership(&self) -> Ownership {
        self.ownership
    }

    #[doc = r" Returns the input's economic purpose."]
    #[must_use]
    pub const fn purpose(&self) -> InputPurpose {
        self.purpose
    }
}

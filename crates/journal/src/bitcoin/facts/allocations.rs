#![doc = "Local and internal value allocation types for Bitcoin transactions."]
use super::{
    Confirmation, ConnectionId, FactsError, InputFact, LocalValueAllocation, Network, OutputFact,
    OwnershipScope, Txid,
};

impl LocalValueAllocation {
    #[doc = r" Returns this owner's allocated provably unspendable value."]
    #[must_use]
    pub const fn burn_sats(&self) -> u64 {
        self.burn_sats
    }
}
#[doc = r" An explicitly attributed transfer between two in-scope wallet owners."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InternalValueAllocation {
    pub(super) from: ConnectionId,
    pub(super) to: ConnectionId,
    pub(super) amount_sats: u64,
}
impl InternalValueAllocation {
    #[doc = r" Creates an attributed in-scope wallet transfer."]
    #[must_use]
    pub const fn new(from: ConnectionId, to: ConnectionId, amount_sats: u64) -> Self {
        Self {
            from,
            to,
            amount_sats,
        }
    }

    #[doc = r" Returns the wallet that supplied the value."]
    #[must_use]
    pub const fn from(&self) -> ConnectionId {
        self.from
    }

    #[doc = r" Returns the wallet that received the value."]
    #[must_use]
    pub const fn to(&self) -> ConnectionId {
        self.to
    }

    #[doc = r" Returns the attributed transfer value in satoshis."]
    #[must_use]
    pub const fn amount_sats(&self) -> u64 {
        self.amount_sats
    }
}
#[doc = r" The outside-scope cohort's explicit share of a collaborative transaction."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OutsideScopeAllocation {
    pub(super) received: u64,
    pub(super) paid: u64,
    pub(super) fee: u64,
    pub(super) burn: u64,
}
impl OutsideScopeAllocation {
    #[doc = r" Creates the aggregate outside-scope allocation."]
    #[must_use]
    pub const fn new(received_sats: u64, paid_sats: u64, fee_sats: u64, burn_sats: u64) -> Self {
        Self {
            received: received_sats,
            paid: paid_sats,
            fee: fee_sats,
            burn: burn_sats,
        }
    }

    #[doc = r" Returns principal received from in-scope wallets."]
    #[must_use]
    pub const fn received_sats(&self) -> u64 {
        self.received
    }

    #[doc = r" Returns principal paid to in-scope wallets."]
    #[must_use]
    pub const fn paid_sats(&self) -> u64 {
        self.paid
    }

    #[doc = r" Returns the outside cohort's allocated miner fee."]
    #[must_use]
    pub const fn fee_sats(&self) -> u64 {
        self.fee
    }

    #[doc = r" Returns the outside cohort's allocated provably unspendable value."]
    #[must_use]
    pub const fn burn_sats(&self) -> u64 {
        self.burn
    }
}
#[doc = r" Complete principal, fee, and burn allocation for a collaborative transaction."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CollaborativeAllocation {
    pub(super) local: Vec<LocalValueAllocation>,
    pub(super) internal: Vec<InternalValueAllocation>,
    pub(super) outside: OutsideScopeAllocation,
}
impl CollaborativeAllocation {
    #[doc = r" Creates a canonical allocation and validates internal transfer edges."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`FactsError`] if a local owner or internal edge is repeated, an"]
    #[doc = r" internal edge is zero, or an internal edge transfers to the same owner."]
    pub fn try_new(
        mut local: Vec<LocalValueAllocation>,
        mut internal: Vec<InternalValueAllocation>,
        outside: OutsideScopeAllocation,
    ) -> Result<Self, FactsError> {
        local.sort_by_key(LocalValueAllocation::owner);
        for (previous, current) in local.iter().zip(local.iter().skip(1)) {
            if previous.owner == current.owner {
                return Err(FactsError::DuplicateAllocationOwner {
                    owner: previous.owner,
                });
            }
        }
        internal.sort_by_key(|allocation| (allocation.from, allocation.to));
        for allocation in &internal {
            if allocation.from == allocation.to {
                return Err(FactsError::InternalAllocationSelfTransfer {
                    owner: allocation.from,
                });
            }
            if allocation.amount_sats == 0 {
                return Err(FactsError::ZeroInternalAllocation {
                    from: allocation.from,
                    to: allocation.to,
                });
            }
        }
        for (previous, current) in internal.iter().zip(internal.iter().skip(1)) {
            if previous.from == current.from && previous.to == current.to {
                return Err(FactsError::DuplicateInternalAllocation {
                    from: previous.from,
                    to: previous.to,
                });
            }
        }
        Ok(Self {
            local,
            internal,
            outside,
        })
    }

    #[doc = r" Returns in-scope allocations in canonical owner order."]
    #[must_use]
    pub fn local(&self) -> &[LocalValueAllocation] {
        &self.local
    }

    #[doc = r" Returns attributed transfers between in-scope wallets in canonical order."]
    #[must_use]
    pub fn internal(&self) -> &[InternalValueAllocation] {
        &self.internal
    }

    #[doc = r" Returns the aggregate outside-scope allocation."]
    #[must_use]
    pub const fn outside(&self) -> OutsideScopeAllocation {
        self.outside
    }
}
#[doc = r" Transaction fields retained for replay and replacement decisions."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TransactionProvenance {
    pub(super) version: i32,
    pub(super) lock_time: u32,
    pub(super) explicitly_rbf: bool,
    pub(super) coinbase: bool,
}
impl TransactionProvenance {
    #[doc = r" Returns the consensus transaction version."]
    #[must_use]
    pub const fn version(&self) -> i32 {
        self.version
    }

    #[doc = r" Returns consensus `nLockTime`."]
    #[must_use]
    pub const fn lock_time(&self) -> u32 {
        self.lock_time
    }

    #[doc = r" Returns explicit BIP125 signaling."]
    #[must_use]
    pub const fn explicitly_rbf(&self) -> bool {
        self.explicitly_rbf
    }

    #[doc = r" Returns whether the transaction has coinbase structure."]
    #[must_use]
    pub const fn is_coinbase(&self) -> bool {
        self.coinbase
    }

    #[doc = r" Returns the coinbase structure as one exclusive disposition."]
    #[must_use]
    pub const fn coinbase_disposition(&self) -> CoinbaseDisposition {
        if self.coinbase {
            CoinbaseDisposition::Coinbase
        } else {
            CoinbaseDisposition::Ordinary
        }
    }
}

#[doc = r" Whether a Bitcoin transaction is a coinbase."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoinbaseDisposition {
    #[doc = r" The transaction is a coinbase."]
    Coinbase,
    #[doc = r" The transaction is not a coinbase."]
    Ordinary,
}
#[doc = r" Transaction-bound wallet evidence supplied by one connection."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionObservation {
    pub(super) source: ConnectionId,
    pub(super) network: Network,
    pub(super) txid: Txid,
    pub(super) confirmation: Option<Confirmation>,
    pub(super) inputs: Vec<InputFact>,
    pub(super) outputs: Vec<OutputFact>,
    pub(super) ownership_scope: OwnershipScope,
    pub(super) allocation: Option<CollaborativeAllocation>,
    pub(super) provenance: TransactionProvenance,
}

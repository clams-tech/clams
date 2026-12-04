#![doc = "Explicit Bitcoin wallet ownership claims, previous-transaction resolution, channel funding and closing evidence, and portable retained processing inputs. It performs no network access, descriptor discovery, persistence or accounting classification, and does not depend on the journal, core or storage crates. `WalletSources` maps observing sources to logical wallets."]
mod inventory;
mod order;
mod ownership;
pub use bitcoin;
pub use order::parent_first;

pub mod archive;
pub mod closing;
pub mod funding;
pub mod policy;
pub use inventory::{
    ChainConfirmation, InventoryError, InventoryLimits, PrevoutError, PrevoutInventory,
    ResolvedPrevout, SpentOutputRecord, TransactionRecord,
};
pub use ownership::{
    EvidenceRef, OwnershipAssertion, OwnershipClaim, OwnershipError, OwnershipIndex,
    OwnershipLimits, OwnershipResolution, OwnershipTarget, ResolvedOwnership, SourceId,
    SourceWallet, WalletSources,
};

#[doc = r" Maximum serialized size, in bytes, of any single transaction the evidence interpreters accept."]
pub const MAX_TRANSACTION_BYTES: usize = 4_000_000;

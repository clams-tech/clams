#![doc = r" Bounded previous-output evidence and deterministic prevout resolution."]

mod records;
pub use records::{ChainConfirmation, InventoryError, InventoryLimits, TransactionRecord};
mod prevouts;
pub use prevouts::{PrevoutError, ResolvedPrevout};
mod spent;
pub use spent::SpentOutputRecord;
mod outputs;
pub use outputs::PrevoutInventory;


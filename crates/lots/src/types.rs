#![doc = r" Validated inputs and explicit outputs for owner-wide inventory."]
mod error;
mod events;
mod references;
mod scope;
mod state;
mod transit;

pub use error::LotError;
pub use events::{Acquisition, CustodyTransfer, Disposal, PositionEvent};
pub use references::{
    CustodyId, CustodyKind, EventId, EventKey, EventKind, EvidenceKind, EvidenceRef,
    MAX_REFERENCE_BYTES, PoolId, PoolKind, Reference, TransferId, TransferKind,
};
pub use scope::{Basis, InventoryLimits, PoolScope, SelectionPolicy};
pub use state::{
    CustodyBalance, DisposalOutcome, InventoryOrigin, LotSelection, LotTotals, OpenLot,
    OpeningInventory,
};

pub use transit::{
    PendingTransfer, TransferEndpoint, TransferOutcome, TransferPhase, TransferPlan,
};

mod custody;
pub use custody::{CustodyCredit, CustodyEvent, CustodyOutcome, CustodySpend, MAX_CUSTODY_CREDITS};

mod payment;
pub use payment::{AllocatedOutflow, PaymentAllocation, PaymentEvent, PaymentOutcome};

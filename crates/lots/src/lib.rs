#![doc = "Pure, deterministic Bitcoin lot inventory with an explicit, caller-chosen selection policy. It connects no wallets, fetches no rates and produces no tax reports. `realized_gains` allocates explicit proceeds over existing disposal outcomes without selecting or mutating inventory again. `LotFold` folds owned-account Bitcoin journal postings into lots, transfers and disposals; callers supply the postings and valuations."]
mod fold;
mod inventory;
pub mod realized_gains;
mod types;

pub use fold::{
    Disposed, FoldError, Gap, JournalInput, Leg, LotFold, PostingInput, Valuation,
    acquisition_journal_id, fiat_value, journal_evidence_id,
};
pub use inventory::Inventory;
pub use types::*;

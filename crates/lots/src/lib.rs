#![doc = "Pure, deterministic Bitcoin lot inventory with an explicit, caller-chosen selection policy. It connects no wallets, fetches no rates and produces no tax reports. `realized_gains` allocates explicit proceeds over existing disposal outcomes without selecting or mutating inventory again. `LotFold` folds owned-account Bitcoin journal postings into lots, transfers and disposals; callers supply the postings and valuations."]
mod fold;
mod inventory;
mod ledger;
mod policy;
mod pool;
pub mod realized_gains;
mod types;

pub use fold::{
    CarryoverBasis, Disposed, FoldError, FoldEvent, Gap, JournalInput, Leg, LotFold, PostingInput,
    Valuation, acquisition_journal_id, fiat_value, journal_evidence_id,
};
pub use inventory::Inventory;
pub use ledger::{
    CutoverIssue, CutoverProblem, DesignationProblem, DisposalTreatment, GainsLedger,
    LedgerDisposal, LedgerError, LedgerSnapshot, MatchedBy, PortfolioTerms, RowTerms,
    SettledDisposal, Settlement, snapshot_basis,
};
pub use policy::{
    AveragePeriod, Boundary, CostMethod, CustodyAllocation, Cutover, CutoverMode, Designation,
    FeePolicy, GainsPolicy, HoldingPeriod, LongTermTax, LossDeferral, MAX_DESIGNATED_LOTS,
    MAX_THRESHOLD_LENGTH, MAX_WINDOW_DAYS, MatchingRule, PeriodUnit, PolicyError, PolicySchedule,
    ReplacementHeld, SelectionScope, Threshold,
};
pub use types::*;

#![doc = r" Realized gains from folded journal postings valued with stored exchange rates."]
#![doc = r""]
#![doc = r" Rate lookup is offline against stored rates."]

mod build;
mod cross_custody;
mod export;
mod other_assets;
mod provenance;
mod publication;
mod replay;
pub(super) mod snapshots;
mod summary;
pub use publication::{RealizedGainsCsvNetwork, RealizedGainsCsvReceipt, RealizedGainsCsvRequest};
mod row;
mod types;
mod valuation;

pub use row::{RealizedGainsAcquisition, RealizedGainsRow, RealizedGainsSource, RowStatus};
pub use types::{
    DesignationUnused, DisposalRate, PeriodInventorySummary, RealizedGainsError,
    RealizedGainsReceipt, RealizedGainsRequest, UnusedDesignation,
};

use types::ValuedDisposal;

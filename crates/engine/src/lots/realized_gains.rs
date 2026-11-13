#![doc = r" Realized gains from folded journal postings valued with stored exchange rates."]
#![doc = r""]
#![doc = r" Rate lookup is offline against stored rates."]

mod build;
mod export;
mod provenance;
mod publication;
pub use publication::{RealizedGainsCsvNetwork, RealizedGainsCsvReceipt, RealizedGainsCsvRequest};
mod row;
mod types;
mod valuation;

pub use row::{RealizedGainsRow, RealizedGainsSource, RowStatus};
pub use types::{DisposalRate, RealizedGainsError, RealizedGainsReceipt, RealizedGainsRequest};

use types::ValuedDisposal;

#![doc = "Offline ordinary Bitcoin accounting: archive records, preparation and outcomes."]

pub(crate) mod model;
pub(in crate::projection) mod records;
use crate::ProjectionError;
pub use model::BitcoinArchiveOptions;
pub(crate) use model::FundingRetainedIdentity;
pub(in crate::projection) mod outcomes;
pub(crate) use outcomes::origin as journal_origin;
pub(crate) mod prepare;

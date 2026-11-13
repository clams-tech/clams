#![doc = "Integrates caller-ordered native balance changes exactly over a half-open period with explicit opening and coverage."]
mod projector;
mod report;
mod types;
pub use projector::TimeWeightedProjector;
pub use report::TimeWeightedReport;
pub use types::{BalanceChange, BalanceError, BalanceEvent, BalancePeriod};

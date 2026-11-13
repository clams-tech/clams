#![doc = "Lightning node operating result. `ProfitProjector` projects explicit node-level economic dispositions without I/O, valuation, lot mutation or channel allocation, in sats at precision 3. Operating result is external routing income minus attributed liquidity and rebalance fees and lifecycle mining fees. Unknown or unresolved components keep a reason and count and prevent a complete net; labels and account names are never evidence of economic intent."]

mod projector;
mod types;
pub use projector::{ProfitProjector, ProfitReport, ProfitTotals};
pub use types::*;

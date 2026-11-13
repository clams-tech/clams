#![doc = "Realized gains from existing economic selections. `calculate_disposal` consumes a `DisposalOutcome` and caller-supplied known or unknown proceeds in the pool's basis asset; it neither selects lots nor mutates inventory, and it uses no rates, CSV or persistence. Results keep disposal, acquisition, custody and basis identities. Principal and fee legs are distinct dispositions, each with its own gain or loss."]

mod projector;
mod summary;

pub use clams_lots::realized_gains::{
    DisposalGains, DisposalLeg, GainRow, GainsError, GainsLimits, GainsRange, Proceeds,
    ProceedsValue, SignedAmount, SignedGain, calculate_disposal,
};
pub use projector::{GainsProjector, GainsReport};
pub use summary::GainsTotals;

#![doc = r" Lightning profitability scope, period, events."]

use clams_ledger::{Amount, AmountError, AssetId, ConnectionId, Timestamp};
use thiserror::Error;

#[doc = r" Explicit node and quantity identity; the caller establishes Bitcoin units."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfitScope {
    #[doc = r" Reporting node."]
    pub node: ConnectionId,
    #[doc = r" Bitcoin asset, expressed in sats at precision three."]
    pub bitcoin_asset: AssetId,
}
#[doc = r" Inclusive start and exclusive end; equal bounds select no events."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfitPeriod {
    #[doc = r" Inclusive UTC start."]
    pub start: Timestamp,
    #[doc = r" Exclusive UTC end."]
    pub end: Timestamp,
}
#[doc = r" Explicit economic disposition; no account-name or signature inference occurs."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfitKind {
    #[doc = r" Fees earned from externally funded forwarding."]
    RoutingIncome,
    #[doc = r" Explicit operating liquidity or rebalance fee."]
    LiquidityCost,
    #[doc = r" Explicit operating channel lifecycle mining fee."]
    LifecycleMiningCost,
    #[doc = r" Ordinary payment fee, disclosed outside operating result."]
    OrdinaryPaymentFee,
    #[doc = r" Candidate cost with unresolved attribution or unknown quantity."]
    Unresolved,
    #[doc = "Known lifecycle fees paid elsewhere, disclosed without assigning them to this node."]
    UnattributedLifecycleCost,
    #[doc = r" Principal, internal movement, or other explicit non-profit disposition."]
    NoProfit,
    #[doc = r" Explicit cost excluded by the supplied operating policy."]
    OutOfScopeCost,
}
#[doc = r" One caller-classified component with its source references."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfitComponent {
    #[doc = r" Economic disposition."]
    pub kind: ProfitKind,
    #[doc = r" Exact quantity."]
    pub amount: Amount,
}
#[doc = r" A whole journal's node-level dispositions, submitted once in source order."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfitEvent {
    #[doc = r" Original UTC timestamp."]
    pub timestamp: Timestamp,
    #[doc = r" Disjoint economic components."]
    pub components: Vec<ProfitComponent>,
}
#[doc = r" Exact signed result; zero uses `Surplus`."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperatingResult {
    #[doc = r" Income equals or exceeds included costs."]
    Surplus(Amount),
    #[doc = r" Included costs exceed income."]
    Deficit(Amount),
}

impl std::fmt::Display for OperatingResult {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Surplus(amount) => write!(formatter, "surplus {amount}"),
            Self::Deficit(amount) => write!(formatter, "deficit {amount}"),
        }
    }
}
#[doc = r" Economic quantities or unresolved-component counts cannot be represented."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProfitError {
    #[doc = "A report counter exceeded its integer representation."]
    #[error("profitability count overflow")]
    Overflow,
    #[doc = r" Exact arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] AmountError),
}

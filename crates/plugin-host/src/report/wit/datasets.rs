#![doc = r" Host-side WIT mirror of optional dataset records in `clams:report@1.0.0`."]

use wasmtime::component::{ComponentType, Lower};

use super::input::Connection;
use super::{Amount, Leg, ReportStatus};

#[doc = r" `report.unused-designation`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct UnusedDesignation {
    #[component(name = "disposal-id")]
    pub(crate) disposal_id: String,
    pub(crate) leg: Leg,
    pub(crate) reason: String,
}

#[doc = r" `report.holding-lot`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct HoldingLot {
    pub(crate) id: String,
    #[component(name = "acquired-at")]
    pub(crate) acquired_at: i64,
    #[component(name = "acquired-date")]
    pub(crate) acquired_date: String,
    pub(crate) quantity: String,
    #[component(name = "cost-basis")]
    pub(crate) cost_basis: Amount,
    #[component(name = "market-value")]
    pub(crate) market_value: Amount,
    #[component(name = "unrealized-gain")]
    pub(crate) unrealized_gain: Amount,
    #[component(name = "holding-period-start")]
    pub(crate) holding_period_start: Option<i64>,
    #[component(name = "holding-period-start-date")]
    pub(crate) holding_period_start_date: Option<String>,
    pub(crate) term: Option<String>,
    pub(crate) evidence: String,
}

#[doc = r" `report.connection-holding`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct ConnectionHolding {
    pub(crate) connection: Connection,
    pub(crate) quantity: String,
}

#[doc = r" `report.holdings-snapshot`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct HoldingsSnapshot {
    #[component(name = "as-of")]
    pub(crate) as_of: i64,
    #[component(name = "as-of-date")]
    pub(crate) as_of_date: String,
    pub(crate) network: String,
    pub(crate) status: ReportStatus,
    pub(crate) asset: String,
    #[component(name = "quantity-precision")]
    pub(crate) quantity_precision: u8,
    #[component(name = "total-quantity")]
    pub(crate) total_quantity: String,
    #[component(name = "known-basis")]
    pub(crate) known_basis: String,
    #[component(name = "unknown-basis-quantity")]
    pub(crate) unknown_basis_quantity: String,
    #[component(name = "market-value")]
    pub(crate) market_value: Amount,
    #[component(name = "unrealized-gain")]
    pub(crate) unrealized_gain: Amount,
    pub(crate) lots: Vec<HoldingLot>,
    pub(crate) connections: Vec<ConnectionHolding>,
}

#[doc = r" `report.balance-sheet-row`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct BalanceSheetRow {
    pub(crate) network: String,
    #[component(name = "account-key")]
    pub(crate) account_key: String,
    #[component(name = "account-name")]
    pub(crate) account_name: String,
    pub(crate) category: String,
    pub(crate) asset: String,
    pub(crate) unit: String,
    pub(crate) balance: String,
    pub(crate) side: String,
}

#[doc = r" `report.balance-sheet-data`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct BalanceSheetData {
    #[component(name = "as-of")]
    pub(crate) as_of: i64,
    #[component(name = "as-of-date")]
    pub(crate) as_of_date: String,
    pub(crate) status: ReportStatus,
    pub(crate) rows: Vec<BalanceSheetRow>,
}

#[doc = r" `report.journal-entry-row`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct JournalEntryRow {
    #[component(name = "journal-id")]
    pub(crate) journal_id: String,
    #[component(name = "event-id")]
    pub(crate) event_id: Option<String>,
    #[component(name = "occurred-at")]
    pub(crate) occurred_at: i64,
    #[component(name = "occurred-date")]
    pub(crate) occurred_date: String,
    #[component(name = "account-name")]
    pub(crate) account_name: String,
    pub(crate) asset: String,
    pub(crate) unit: String,
    pub(crate) side: String,
    pub(crate) amount: String,
    pub(crate) role: String,
    pub(crate) connection: Connection,
    pub(crate) network: Option<String>,
    pub(crate) note: Option<String>,
    pub(crate) tags: Vec<String>,
}

#[doc = r" `report.lightning-node-pnl`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct LightningNodePnl {
    pub(crate) connection: Connection,
    pub(crate) status: ReportStatus,
    #[component(name = "routing-income-msat")]
    pub(crate) routing_income_msat: u64,
    #[component(name = "liquidity-cost-msat")]
    pub(crate) liquidity_cost_msat: u64,
    #[component(name = "lifecycle-mining-cost-msat")]
    pub(crate) lifecycle_mining_cost_msat: u64,
    #[component(name = "net-profit-msat")]
    pub(crate) net_profit_msat: i64,
    #[component(name = "average-capital-msat")]
    pub(crate) average_capital_msat: Option<u64>,
    #[component(name = "annualized-yield")]
    pub(crate) annualized_yield: Option<String>,
}

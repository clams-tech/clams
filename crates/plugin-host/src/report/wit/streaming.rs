#![doc = r" Host-side WIT mirror of the optional `clams:report/streaming@1.0.0` interface."]

use wasmtime::component::{ComponentType, Lower};

use super::datasets::{BalanceSheetData, HoldingsSnapshot, LightningNodePnl, UnusedDesignation};
use super::input::{PluginOption, TaxYear};
use super::{Amount, License, ReportStatus};

#[doc = r" The optional streaming export interface a `clams:report@1.x` plugin may provide."]
pub(crate) const INTERFACE: &str = "clams:report/streaming@1.0.0";

#[doc = r" `streaming.report-header`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct ReportHeader {
    #[component(name = "tax-year")]
    pub(crate) tax_year: TaxYear,
    pub(crate) currency: String,
    pub(crate) precision: u8,
    #[component(name = "cost-methods")]
    pub(crate) cost_methods: Vec<String>,
    pub(crate) options: Vec<PluginOption>,
    pub(crate) license: Option<License>,
    pub(crate) holdings: Option<Vec<HoldingsSnapshot>>,
    #[component(name = "balance-sheet")]
    pub(crate) balance_sheet: Option<BalanceSheetData>,
    #[component(name = "lightning-pnl")]
    pub(crate) lightning_pnl: Option<Vec<LightningNodePnl>>,
}

#[doc = r" `streaming.network-summary`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct NetworkSummary {
    pub(crate) network: String,
    pub(crate) status: ReportStatus,
    #[component(name = "fee-cost")]
    pub(crate) fee_cost: String,
    #[component(name = "disallowed-loss")]
    pub(crate) disallowed_loss: String,
    #[component(name = "rate-gap-disposals")]
    pub(crate) rate_gap_disposals: u64,
    #[component(name = "provisional-disposals")]
    pub(crate) provisional_disposals: u64,
    #[component(name = "history-gaps")]
    pub(crate) history_gaps: u64,
    #[component(name = "opening-quantity-msat")]
    pub(crate) opening_quantity_msat: u64,
    #[component(name = "opening-basis")]
    pub(crate) opening_basis: Amount,
    #[component(name = "acquired-quantity-msat")]
    pub(crate) acquired_quantity_msat: u64,
    #[component(name = "acquired-basis")]
    pub(crate) acquired_basis: Amount,
    #[component(name = "closing-quantity-msat")]
    pub(crate) closing_quantity_msat: u64,
    #[component(name = "closing-basis")]
    pub(crate) closing_basis: Amount,
    #[component(name = "unused-designations")]
    pub(crate) unused_designations: Vec<UnusedDesignation>,
}

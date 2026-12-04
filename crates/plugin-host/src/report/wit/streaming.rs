#![doc = r" Host-side WIT mirror of the `clams:report/streaming` interface."]

use wasmtime::component::{ComponentType, Lower};

use super::datasets::{BalanceSheetData, HoldingsSnapshot, LightningNodePnl, UnusedDesignation};
use super::input::{PluginOption, TaxYear};
use super::{Amount, License, ReportStatus};
use crate::manifest::PluginVersion;

#[doc = r" The streaming export interface a `clams:report/streaming-report-plugin` plugin provides for `version`."]
pub(crate) fn interface(version: PluginVersion) -> String {
    format!("clams:report/streaming@{version}")
}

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
    pub(crate) asset: String,
    #[component(name = "quantity-precision")]
    pub(crate) quantity_precision: u8,
    #[component(name = "opening-quantity")]
    pub(crate) opening_quantity: String,
    #[component(name = "opening-basis")]
    pub(crate) opening_basis: Amount,
    #[component(name = "acquired-quantity")]
    pub(crate) acquired_quantity: String,
    #[component(name = "acquired-basis")]
    pub(crate) acquired_basis: Amount,
    #[component(name = "closing-quantity")]
    pub(crate) closing_quantity: String,
    #[component(name = "closing-basis")]
    pub(crate) closing_basis: Amount,
    #[component(name = "unused-designations")]
    pub(crate) unused_designations: Vec<UnusedDesignation>,
}

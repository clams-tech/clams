#![doc = r" Host-side mirror of the `clams:report` input in `wit/report.wit`."]

use wasmtime::component::{ComponentType, Lower};

use super::datasets::{
    BalanceSheetData, HoldingsSnapshot, JournalEntryRow, LightningNodePnl, UnusedDesignation,
};
use super::{Amount, Leg, License, ReportStatus};
use crate::manifest::PluginVersion;

#[doc = r" The export interface a `clams:report/report-plugin` plugin provides for `version`."]
pub(crate) fn interface(version: PluginVersion) -> String {
    format!("clams:report/report@{version}")
}

#[doc = r" `report.settlement`."]
#[derive(ComponentType, Lower, Clone, Copy)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum Settlement {
    #[component(name = "final")]
    Final,
    #[component(name = "provisional")]
    Provisional,
}

#[doc = r" `report.connection`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct Connection {
    pub(crate) id: String,
    pub(crate) label: String,
}

#[doc = r" `report.acquisition`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct Acquisition {
    pub(crate) id: String,
    #[component(name = "acquired-at")]
    pub(crate) acquired_at: i64,
    #[component(name = "acquired-date")]
    pub(crate) acquired_date: String,
    pub(crate) evidence: String,
}

#[doc = r" `report.matched-by`."]
#[derive(ComponentType, Lower)]
#[component(variant)]
pub(crate) enum MatchedBy {
    #[component(name = "method")]
    Method,
    #[component(name = "designation")]
    Designation,
    #[component(name = "rule")]
    Rule(String),
    #[component(name = "pool")]
    Pool,
}

#[doc = r" `report.portfolio-cession`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct PortfolioCession {
    #[component(name = "portfolio-value")]
    pub(crate) portfolio_value: Amount,
    #[component(name = "pta-before")]
    pub(crate) pta_before: Amount,
    #[component(name = "pta-after")]
    pub(crate) pta_after: Amount,
}

#[doc = r" `report.gain-row`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct GainRow {
    #[component(name = "disposal-id")]
    pub(crate) disposal_id: String,
    pub(crate) acquisition: Option<Acquisition>,
    pub(crate) asset: String,
    pub(crate) quantity: String,
    #[component(name = "quantity-precision")]
    pub(crate) quantity_precision: u8,
    #[component(name = "disposed-at")]
    pub(crate) disposed_at: i64,
    #[component(name = "disposed-date")]
    pub(crate) disposed_date: String,
    pub(crate) leg: Leg,
    pub(crate) proceeds: Amount,
    #[component(name = "cost-basis")]
    pub(crate) cost_basis: Amount,
    pub(crate) gain: Amount,
    pub(crate) term: Option<String>,
    #[component(name = "matched-by")]
    pub(crate) matched_by: MatchedBy,
    #[component(name = "designated-at")]
    pub(crate) designated_at: Option<i64>,
    pub(crate) status: String,
    pub(crate) settlement: Settlement,
    pub(crate) connections: Vec<Connection>,
    #[component(name = "disallowed-loss")]
    pub(crate) disallowed_loss: Option<String>,
    #[component(name = "gross-proceeds")]
    pub(crate) gross_proceeds: Amount,
    #[component(name = "selling-expense")]
    pub(crate) selling_expense: Option<String>,
    #[component(name = "basis-adjustment")]
    pub(crate) basis_adjustment: Option<String>,
    #[component(name = "holding-period-start")]
    pub(crate) holding_period_start: Option<i64>,
    #[component(name = "holding-period-start-date")]
    pub(crate) holding_period_start_date: Option<String>,
    pub(crate) treatment: String,
    pub(crate) grandfathered: bool,
    #[component(name = "activity-kind")]
    pub(crate) activity_kind: String,
    pub(crate) note: Option<String>,
    #[component(name = "rate-price")]
    pub(crate) rate_price: Option<String>,
    #[component(name = "rate-source")]
    pub(crate) rate_source: Option<String>,
    pub(crate) portfolio: Option<PortfolioCession>,
    #[component(name = "cost-method")]
    pub(crate) cost_method: String,
    #[component(name = "disposal-evidence")]
    pub(crate) disposal_evidence: String,
    pub(crate) tags: Vec<String>,
}

#[doc = r" `report.network-gains`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct NetworkGains {
    pub(crate) network: String,
    pub(crate) status: ReportStatus,
    pub(crate) rows: Vec<GainRow>,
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

#[doc = r" `report.tax-year`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct TaxYear {
    pub(crate) year: i32,
    #[component(name = "first-day")]
    pub(crate) first_day: String,
    #[component(name = "last-day")]
    pub(crate) last_day: String,
    pub(crate) start: i64,
    pub(crate) end: i64,
    #[component(name = "time-zone")]
    pub(crate) time_zone: String,
}

#[doc = r" `report.option-value`."]
#[derive(ComponentType, Lower)]
#[component(variant)]
pub(crate) enum OptionValue {
    #[component(name = "text")]
    Text(String),
    #[component(name = "text-list")]
    TextList(Vec<String>),
    #[component(name = "flag")]
    Flag(bool),
    #[component(name = "integer")]
    Integer(i64),
    #[component(name = "decimal")]
    Decimal(String),
    #[component(name = "date")]
    Date(String),
}

#[doc = r" `report.plugin-option`."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct PluginOption {
    pub(crate) name: String,
    pub(crate) value: OptionValue,
}

#[doc = r" `report.report-input`: everything a render call receives, and nothing more."]
#[derive(ComponentType, Lower)]
#[component(record)]
pub(crate) struct ReportInput {
    #[component(name = "tax-year")]
    pub(crate) tax_year: TaxYear,
    pub(crate) currency: String,
    pub(crate) precision: u8,
    #[component(name = "cost-methods")]
    pub(crate) cost_methods: Vec<String>,
    pub(crate) options: Vec<PluginOption>,
    pub(crate) networks: Vec<NetworkGains>,
    pub(crate) license: Option<License>,
    pub(crate) holdings: Option<Vec<HoldingsSnapshot>>,
    #[component(name = "balance-sheet")]
    pub(crate) balance_sheet: Option<BalanceSheetData>,
    #[component(name = "journal-entries")]
    pub(crate) journal_entries: Option<Vec<JournalEntryRow>>,
    #[component(name = "lightning-pnl")]
    pub(crate) lightning_pnl: Option<Vec<LightningNodePnl>>,
}

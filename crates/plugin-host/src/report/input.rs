#![doc = r" What one render call hands a report plugin: the tax year, currency, cost methods, options, each network's gain rows labelled with the manifest's holding-period terms, and the plugin's license when its manifest declares one."]

use clams_ledger::{Amount, ReportStatus, Timestamp};
use clams_lots::{Basis, CostMethod, DisposalTreatment, MatchedBy, PortfolioTerms, Settlement};
use clams_reports::realized_gains::{DisposalLeg, ProceedsValue, SignedGain};
use clams_reports::tax_year::TaxYear;

use crate::license::License;
use crate::manifest::PluginOption;

mod datasets;
mod header;
mod lower;

pub use datasets::{
    ReportBalanceSheet, ReportBalanceSheetRow, ReportConnectionHolding, ReportHoldingLot,
    ReportHoldings, ReportJournalRow, ReportLightningPnl, ReportUnusedDesignation,
};
pub use header::ReportHeader;
pub(super) use lower::{lower_journal_chunk, lower_network_summary, lower_row};

#[doc = r" The acquisition lot a row's units came from."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportAcquisition {
    #[doc = r" The lot's identity."]
    pub id: String,
    #[doc = r" When the lot was acquired."]
    pub acquired_at: Timestamp,
    #[doc = r" Evidence reference of the acquisition."]
    pub evidence: String,
}

#[doc = r" The units one disposal leg took from one acquisition lot or from a pooled position."]
#[derive(Clone, Debug)]
pub struct ReportRow {
    #[doc = r" The disposal's identity, shared by its rows."]
    pub disposal_id: String,
    #[doc = r" The acquisition lot; `None` for a pooled row, which has no holding period."]
    pub acquisition: Option<ReportAcquisition>,
    #[doc = r" Exact asset code, such as `BTC`."]
    pub asset: String,
    #[doc = r" Exact non-negative quantity taken in the asset's accounting unit."]
    pub quantity: Amount,
    #[doc = r" When the disposal happened."]
    pub disposed_at: Timestamp,
    #[doc = r" Principal or fee."]
    pub leg: DisposalLeg,
    #[doc = r" The allocated proceeds, known or unknown."]
    pub proceeds: ProceedsValue,
    #[doc = r" The cost basis, known or unknown."]
    pub cost_basis: Basis,
    #[doc = r" The gain or loss, present only when basis and proceeds are known."]
    pub gain: Option<SignedGain>,
    #[doc = r" The row's stable status name, such as `complete` or `missing_rate`."]
    pub status: String,
    #[doc = r" Whether the row's cost is final or can still change."]
    pub settlement: Settlement,
    #[doc = r" What matched the row's units to the disposal."]
    pub matched_by: MatchedBy,
    #[doc = r" When the user recorded the designation that matched the row; `None` unless"]
    #[doc = r" `matched_by` is a designation."]
    pub designated_at: Option<Timestamp>,
    #[doc = r" The connections whose owned units the disposal spent, in id order."]
    pub connections: Vec<ReportConnection>,
    #[doc = r" The part of the row's loss the policy disallows, already carried into the replacement"]
    #[doc = r" lot's basis; `None` when none is."]
    pub disallowed_loss: Option<Amount>,
    #[doc = r" Gross proceeds before deducting selling expenses."]
    pub gross_proceeds: ProceedsValue,
    #[doc = r" Selling expense allocated to this row."]
    pub selling_expense: Option<Amount>,
    #[doc = r" Disallowed loss from an earlier disposal carried into this row's cost basis."]
    pub basis_adjustment: Option<Amount>,
    #[doc = r" Effective holding-period start timestamp when different from `acquisition.acquired_at`."]
    pub holding_period_start: Option<Timestamp>,
    #[doc = r" Disposal tax treatment (`Taxable`, `NonRealization`, or `WriteOff`)."]
    pub treatment: DisposalTreatment,
    #[doc = r" Whether this row drew from a pre-cutover grandfathered pool."]
    pub grandfathered: bool,
    #[doc = r" Source journal activity kind."]
    pub activity_kind: String,
    #[doc = r" User note attached to the disposal event, if any."]
    pub note: Option<String>,
    #[doc = r" Applied fiat rate price text when proceeds came from a cached rate."]
    pub rate_price: Option<String>,
    #[doc = r" Applied rate source identifier when proceeds came from a cached rate."]
    pub rate_source: Option<String>,
    #[doc = r" Form 2086 portfolio-proportional cession terms, if applicable."]
    pub portfolio: Option<PortfolioTerms>,
    #[doc = r" Cost method of the gains policy in force at the disposal."]
    pub cost_method: CostMethod,
    #[doc = r" Evidence reference of the disposal."]
    pub disposal_evidence: String,
    #[doc = r" User tags attached to the disposal event."]
    pub tags: Vec<String>,
}

#[doc = r" A connection of the book, as a report plugin sees it."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportConnection {
    #[doc = r" The connection's id."]
    pub id: String,
    #[doc = r" The connection's label."]
    pub label: String,
}

#[doc = r" Summary header for one source network before streaming its realized-gain rows."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ReportNetworkSummary {
    #[doc = r" The source network."]
    pub network: String,
    #[doc = r" Exact asset code for the pool's quantities, such as `BTC`."]
    pub asset: String,
    #[doc = r" The pool's overall status."]
    pub status: ReportStatus,
    #[doc = r" Known value of unattached fee units in the tax year."]
    pub fee_cost: Amount,
    #[doc = r" Total disallowed loss in the tax year carried into replacement lots."]
    pub disallowed_loss: Amount,
    #[doc = r" Disposal legs in the tax year whose proceeds lacked a usable rate."]
    pub rate_gap_disposals: u64,
    #[doc = r" Disposal legs in the tax year whose cost is provisional."]
    pub provisional_disposals: u64,
    #[doc = r" Unfunded spends (history gaps) in the network's history."]
    pub history_gaps: u64,
    #[doc = r" Opening inventory at the start of the tax year."]
    pub opening_quantity: Amount,
    #[doc = r" Opening cost basis at the start of the tax year."]
    pub opening_basis: Basis,
    #[doc = r" Total acquired during the tax year."]
    pub acquired_quantity: Amount,
    #[doc = r" Total cost basis acquired during the tax year."]
    pub acquired_basis: Basis,
    #[doc = r" Closing inventory at the end of the tax year."]
    pub closing_quantity: Amount,
    #[doc = r" Closing cost basis at the end of the tax year."]
    pub closing_basis: Basis,
    #[doc = r" Saved lot designations not applied to any disposal in this network."]
    pub unused_designations: Vec<ReportUnusedDesignation>,
}

impl ReportNetworkSummary {
    #[doc = r" Constructs a network summary from a [`ReportNetwork`] without cloning its rows."]
    #[must_use]
    pub fn from_network(network: &ReportNetwork) -> Self {
        Self {
            network: network.network.clone(),
            asset: network.asset.clone(),
            status: network.status,
            fee_cost: network.fee_cost,
            disallowed_loss: network.disallowed_loss,
            rate_gap_disposals: network.rate_gap_disposals,
            provisional_disposals: network.provisional_disposals,
            history_gaps: network.history_gaps,
            opening_quantity: network.opening_quantity,
            opening_basis: network.opening_basis.clone(),
            acquired_quantity: network.acquired_quantity,
            acquired_basis: network.acquired_basis.clone(),
            closing_quantity: network.closing_quantity,
            closing_basis: network.closing_basis.clone(),
            unused_designations: network.unused_designations.clone(),
        }
    }
}

#[doc = r" One source network's gains for the tax year."]
#[derive(Clone, Debug)]
pub struct ReportNetwork {
    #[doc = r" The source network."]
    pub network: String,
    #[doc = r" Exact asset code for the pool's quantities, such as `BTC`."]
    pub asset: String,
    #[doc = r" The pool's overall status."]
    pub status: ReportStatus,
    #[doc = r" The rows, in causal order."]
    pub rows: Vec<ReportRow>,
    #[doc = r" Known value of unattached fee units in the tax year."]
    pub fee_cost: Amount,
    #[doc = r" Total disallowed loss in the tax year carried into replacement lots."]
    pub disallowed_loss: Amount,
    #[doc = r" Disposal legs in the tax year whose proceeds lacked a usable rate."]
    pub rate_gap_disposals: u64,
    #[doc = r" Disposal legs in the tax year whose cost is provisional."]
    pub provisional_disposals: u64,
    #[doc = r" Unfunded spends (history gaps) in the network's history."]
    pub history_gaps: u64,
    #[doc = r" Opening inventory at the start of the tax year."]
    pub opening_quantity: Amount,
    #[doc = r" Opening cost basis at the start of the tax year."]
    pub opening_basis: Basis,
    #[doc = r" Total acquired during the tax year."]
    pub acquired_quantity: Amount,
    #[doc = r" Total cost basis acquired during the tax year."]
    pub acquired_basis: Basis,
    #[doc = r" Closing inventory at the end of the tax year."]
    pub closing_quantity: Amount,
    #[doc = r" Closing cost basis at the end of the tax year."]
    pub closing_basis: Basis,
    #[doc = r" Saved lot designations not applied to any disposal in this network."]
    pub unused_designations: Vec<ReportUnusedDesignation>,
}

#[doc = r" The complete input of one render call. The plugin sees exactly these facts, with each row's"]
#[doc = r" holding-period term added from its manifest."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ReportRequest {
    #[doc = r" The reported tax year and its time zone."]
    pub tax_year: TaxYear,
    #[doc = r" The report currency's code."]
    pub currency: String,
    #[doc = r" The fractional digits of every known amount."]
    pub precision: u8,
    #[doc = r" The cost method of each gains policy in force during the tax year, in time order."]
    pub cost_methods: Vec<CostMethod>,
    #[doc = r" The plugin's options with their values, validated against its manifest."]
    pub options: Vec<PluginOption>,
    #[doc = r" Each network's gains."]
    pub networks: Vec<ReportNetwork>,
    #[doc = r" The stored license, exactly when the plugin's manifest declares `[license]`."]
    pub license: Option<License>,
    #[doc = r" The current time in Unix seconds, handed to the plugin with its license."]
    pub now: i64,
    #[doc = r" Year-end holdings snapshots, populated when manifest `inputs` includes `holdings`."]
    pub holdings: Option<Vec<ReportHoldings>>,
    #[doc = r" Year-end balance sheet, populated when manifest `inputs` includes `balance_sheet`."]
    pub balance_sheet: Option<ReportBalanceSheet>,
    #[doc = r" Tax-year journal rows, populated when manifest `inputs` includes `journal_entries`."]
    pub journal_entries: Option<Vec<ReportJournalRow>>,
    #[doc = r" Tax-year Lightning node P&L, populated when manifest `inputs` includes `lightning_pnl`."]
    pub lightning_pnl: Option<Vec<ReportLightningPnl>>,
}

impl ReportRequest {
    #[doc = r" Constructs a render request with required tax year, currency, precision, and clock."]
    #[must_use]
    pub fn new(tax_year: TaxYear, currency: String, precision: u8, now: i64) -> Self {
        Self::from_header(ReportHeader::new(tax_year, currency, precision, now))
    }

    #[doc = r" Constructs a render request from pre-built [`ReportHeader`] metadata and non-row datasets."]
    #[must_use]
    pub fn from_header(header: ReportHeader) -> Self {
        Self {
            tax_year: header.tax_year,
            currency: header.currency,
            precision: header.precision,
            cost_methods: header.cost_methods,
            options: header.options,
            networks: Vec::new(),
            license: header.license,
            now: header.now,
            holdings: header.holdings,
            balance_sheet: header.balance_sheet,
            journal_entries: None,
            lightning_pnl: header.lightning_pnl,
        }
    }

    #[doc = r" Replaces the header metadata and non-row datasets on this request."]
    #[must_use]
    pub fn with_header(mut self, header: ReportHeader) -> Self {
        self.tax_year = header.tax_year;
        self.currency = header.currency;
        self.precision = header.precision;
        self.cost_methods = header.cost_methods;
        self.options = header.options;
        self.license = header.license;
        self.now = header.now;
        self.holdings = header.holdings;
        self.balance_sheet = header.balance_sheet;
        self.lightning_pnl = header.lightning_pnl;
        self
    }

    #[doc = r" Sets the per-network realized gains inputs."]
    #[must_use]
    pub fn with_networks(mut self, networks: Vec<ReportNetwork>) -> Self {
        self.networks = networks;
        self
    }

    #[doc = r" Sets the journal entries dataset."]
    #[must_use]
    pub fn with_journal_entries(mut self, journal_entries: Option<Vec<ReportJournalRow>>) -> Self {
        self.journal_entries = journal_entries;
        self
    }

    #[doc = r" Extracts the compact header metadata and non-row datasets for streaming."]
    #[must_use]
    pub fn header(&self) -> ReportHeader {
        ReportHeader {
            tax_year: self.tax_year,
            currency: self.currency.clone(),
            precision: self.precision,
            cost_methods: self.cost_methods.clone(),
            options: self.options.clone(),
            license: self.license.clone(),
            now: self.now,
            holdings: self.holdings.clone(),
            balance_sheet: self.balance_sheet.clone(),
            lightning_pnl: self.lightning_pnl.clone(),
        }
    }
}

impl From<ReportHeader> for ReportRequest {
    fn from(header: ReportHeader) -> Self {
        Self::from_header(header)
    }
}

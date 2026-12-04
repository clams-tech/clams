#![doc = r" Compact header metadata and non-row datasets for starting a streaming report session."]

use clams_lots::CostMethod;
use clams_reports::tax_year::TaxYear;

use super::{ReportBalanceSheet, ReportHoldings, ReportLightningPnl};
use crate::license::License;
use crate::manifest::PluginOption;

#[doc = r" Compact header metadata and non-row datasets for starting a streaming report session."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ReportHeader {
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
    #[doc = r" The stored license, exactly when the plugin's manifest declares `[license]`."]
    pub license: Option<License>,
    #[doc = r" The current time in Unix seconds, handed to the plugin with its license."]
    pub now: i64,
    #[doc = r" Year-end holdings snapshots, populated when manifest `inputs` includes `holdings`."]
    pub holdings: Option<Vec<ReportHoldings>>,
    #[doc = r" Year-end balance sheet, populated when manifest `inputs` includes `balance_sheet`."]
    pub balance_sheet: Option<ReportBalanceSheet>,
    #[doc = r" Tax-year Lightning node P&L, populated when manifest `inputs` includes `lightning_pnl`."]
    pub lightning_pnl: Option<Vec<ReportLightningPnl>>,
}

impl ReportHeader {
    #[doc = r" Constructs a streaming report header with required tax year, currency, precision, and clock."]
    #[must_use]
    pub const fn new(tax_year: TaxYear, currency: String, precision: u8, now: i64) -> Self {
        Self {
            tax_year,
            currency,
            precision,
            cost_methods: Vec::new(),
            options: Vec::new(),
            license: None,
            now,
            holdings: None,
            balance_sheet: None,
            lightning_pnl: None,
        }
    }

    #[doc = r" Sets the cost methods in force during the tax year."]
    #[must_use]
    pub fn with_cost_methods(mut self, cost_methods: Vec<CostMethod>) -> Self {
        self.cost_methods = cost_methods;
        self
    }

    #[doc = r" Sets the resolved plugin options."]
    #[must_use]
    pub fn with_options(mut self, options: Vec<PluginOption>) -> Self {
        self.options = options;
        self
    }

    #[doc = r" Sets the stored plugin license."]
    #[must_use]
    pub fn with_license(mut self, license: Option<License>) -> Self {
        self.license = license;
        self
    }

    #[doc = r" Sets the holdings dataset."]
    #[must_use]
    pub fn with_holdings(mut self, holdings: Option<Vec<ReportHoldings>>) -> Self {
        self.holdings = holdings;
        self
    }

    #[doc = r" Sets the balance-sheet dataset."]
    #[must_use]
    pub fn with_balance_sheet(mut self, balance_sheet: Option<ReportBalanceSheet>) -> Self {
        self.balance_sheet = balance_sheet;
        self
    }

    #[doc = r" Sets the Lightning P&L dataset."]
    #[must_use]
    pub fn with_lightning_pnl(mut self, lightning_pnl: Option<Vec<ReportLightningPnl>>) -> Self {
        self.lightning_pnl = lightning_pnl;
        self
    }
}

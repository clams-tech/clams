#![doc = r" Why exporting a report through an installed report plugin failed."]

use clams_journal::plugin::PluginId;
use clams_lots::{CostMethod, SelectionScope};
use clams_plugin_host::{OptionError, PluginError};
use clams_reports::tax_year::TaxYearError;
use clams_storage_sqlite::api::StorageError;

use super::PolicyInForce;
use crate::lots::RealizedGainsError;

#[doc = r" Why a report could not be exported."]
#[derive(Debug, thiserror::Error)]
pub enum ReportExportError {
    #[doc = r" The plugin does not accept reports computed with a gains policy's cost method."]
    #[error(
        "plugin {plugin} accepts reports computed with the cost methods {accepted}, not {} of {policy}; pass --method with one of those or save one with settings set",
        method.as_str()
    )]
    Method {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" Which policy of the schedule, as [`PolicyInForce`] names it."]
        policy: PolicyInForce,
        #[doc = r" The policy's cost method."]
        method: CostMethod,
        #[doc = r" The methods its manifest accepts, comma separated."]
        accepted: String,
    },
    #[doc = r" The plugin does not accept reports computed with a gains policy's selection scope."]
    #[error(
        "plugin {plugin} accepts reports computed with the selection scopes {accepted}, not {} of {policy}; pass --scope with one of those or save one with settings set",
        scope.as_str()
    )]
    Scope {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" Which policy of the schedule, as [`PolicyInForce`] names it."]
        policy: PolicyInForce,
        #[doc = r" The policy's selection scope."]
        scope: SelectionScope,
        #[doc = r" The scopes its manifest accepts, comma separated."]
        accepted: String,
    },
    #[doc = r" A gains policy defers losses, and the plugin's manifest does not accept loss deferral."]
    #[error(
        "plugin {plugin} does not accept reports computed with loss deferral, which {policy} uses; export under a gains policy without --loss-deferral, or use a report plugin whose manifest sets loss_deferral = true"
    )]
    Deferral {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" Which policy of the schedule, as [`PolicyInForce`] names it."]
        policy: PolicyInForce,
    },
    #[doc = r" The reporting currency is not accepted by the plugin's manifest."]
    #[error(
        "plugin {plugin} accepts reports in {accepted}, not {currency}; pass --fiat with one of those or change the book's reporting currency"
    )]
    Currency {
        #[doc = r" The plugin."]
        plugin: PluginId,
        #[doc = r" The requested currency."]
        currency: String,
        #[doc = r" The accepted currencies, comma separated."]
        accepted: String,
    },
    #[doc = r" The user's options do not suit the plugin's declared options."]
    #[error(transparent)]
    Options(#[from] OptionError),
    #[doc = r" The tax year is outside the supported years."]
    #[error(transparent)]
    TaxYear(#[from] TaxYearError),
    #[doc = r" The reporting currency is not a registered asset."]
    #[error("fiat asset {0} is not registered; add it with asset add using native-fiat valuation")]
    UnregisteredFiat(String),
    #[doc = r" A row's quantity is not a whole number of millisatoshis that fits 64 bits."]
    #[error("disposal {0} has a quantity that is not a whole number of millisatoshis")]
    Quantity(String),
    #[doc = r" Reading the book failed."]
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[doc = r" Computing the realized gains failed."]
    #[error(transparent)]
    Gains(#[from] RealizedGainsError),
    #[doc = r" Computing year-end holdings failed."]
    #[error(transparent)]
    Holdings(crate::lots::LotsError),
    #[doc = r" Computing the balance sheet failed."]
    #[error(transparent)]
    BalanceSheet(crate::balance_sheet::BalanceSheetReadError),
    #[doc = r" Reading journal entries failed."]
    #[error(transparent)]
    JournalEntries(crate::JournalEntriesReadError),
    #[doc = r" Computing Lightning P&L failed."]
    #[error(transparent)]
    LightningPnl(crate::JournalReadError),
    #[doc = r" Preparing report dataset metadata failed."]
    #[error("preparing report dataset failed: {0}")]
    Metadata(String),
    #[doc = r" The plugin failed, broke the sandbox or returned invalid output."]
    #[error(transparent)]
    Plugin(#[from] PluginError),
}

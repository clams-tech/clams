#![doc = r" Runs an installed report plugin over one tax year of the book's realized gains: refuses a gains policy in force in the year or options the plugin does not accept, reads the tax year from the plugin's start day in the gains policy's time zone, maps each row to the plugin's input and validates what it returns."]

mod datasets;
mod error;
mod gains_convert;
mod lightning_pnl;
mod policy;
mod stream;

use clams_ledger::{ReportStatus, Timestamp};
use clams_lots::{CostMethod, PolicySchedule};
use clams_plugin_host::{
    CallControl, License, PluginOption, ReportDataset, ReportHeader, ReportNetwork, ReportPlugin,
    ReportRequest,
};
use clams_rates::FiatCode;
use clams_reports::realized_gains::{GainsLimits, GainsRange};
use clams_reports::tax_year::TaxYear;
use clams_storage_sqlite::api::journal::JournalReadLimits;

pub use error::ReportExportError;
use gains_convert::network;
use policy::cost_methods;
pub use policy::{PolicyInForce, check_currency, check_options, check_policy, plugin_tax_year};

use crate::lots::{RealizedGainsError, RealizedGainsRequest};
use crate::{CancellationToken, EngineRead};

#[doc = r" One report to export: whose gains, for which tax year, and the license the plugin receives."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ReportExportRequest {
    #[doc = r" The registered reporting currency."]
    pub fiat: FiatCode,
    #[doc = r" The dated gains policies the gains are computed with; the plugin must accept every one in"]
    #[doc = r" force during the tax year."]
    pub policy: PolicySchedule,
    #[doc = r" One source network, or every network when absent."]
    pub network: Option<String>,
    #[doc = r" The reported tax year, from [`plugin_tax_year`]; disposals inside it are exported."]
    pub tax_year: TaxYear,
    #[doc = r" The plugin's options, validated by [`check_options`]."]
    pub options: Vec<PluginOption>,
    #[doc = r" Bounds on the gains computation."]
    pub limits: GainsLimits,
    #[doc = r" The stored license from [`crate::plugins::required_license`], passed exactly when the"]
    #[doc = r" plugin's manifest declares `[license]`."]
    pub license: Option<License>,
}

impl ReportExportRequest {
    #[doc = r" Creates a report export request for `fiat`, `policy`, `tax_year`, and `limits`."]
    #[must_use]
    pub const fn new(
        fiat: FiatCode,
        policy: PolicySchedule,
        tax_year: TaxYear,
        limits: GainsLimits,
    ) -> Self {
        Self {
            fiat,
            policy,
            network: None,
            tax_year,
            options: Vec::new(),
            limits,
            license: None,
        }
    }

    #[doc = r" Restricts the report to one source network."]
    #[must_use]
    pub fn with_network(mut self, network: Option<String>) -> Self {
        self.network = network;
        self
    }

    #[doc = r" Attaches validated plugin options."]
    #[must_use]
    pub fn with_options(mut self, options: Vec<PluginOption>) -> Self {
        self.options = options;
        self
    }

    #[doc = r" Attaches the stored license when the plugin declares `[license]`."]
    #[must_use]
    pub fn with_license(mut self, license: Option<License>) -> Self {
        self.license = license;
        self
    }
}

#[doc = r" One network's part of an exported report."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedNetwork {
    #[doc = r" The source network."]
    pub network: String,
    #[doc = r" The pool's overall status for the tax year."]
    pub status: ReportStatus,
    #[doc = r" How many gain rows the plugin received."]
    pub rows: usize,
}

#[doc = r" A rendered report: the plugin's validated output and what it was rendered from."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ExportedReport {
    #[doc = r" The validated files and document."]
    pub output: clams_plugin_host::ReportOutput,
    #[doc = r" Each network the plugin received, in order."]
    pub networks: Vec<ExportedNetwork>,
}


impl EngineRead<'_> {
    #[doc = r" Computes the manifest-declared datasets of `request.tax_year` and renders them"]
    #[doc = r" through `plugin`, each row labelled with the plugin's holding-period terms."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`ReportExportError::Method`], [`ReportExportError::Scope`],"]
    #[doc = r" [`ReportExportError::Deferral`] or [`ReportExportError::Currency`] before any"]
    #[doc = r" computation when the plugin rejects the policy or currency, an unregistered currency,"]
    #[doc = r" cancellation, a dataset failure, or the plugin's own failure or invalid output."]
    pub fn export_report(
        &self,
        plugin: &ReportPlugin,
        request: &ReportExportRequest,
        now: Timestamp,
        cancellation: &CancellationToken,
    ) -> Result<ExportedReport, ReportExportError> {
        if cancellation.is_cancelled() {
            return Err(ReportExportError::Cancelled);
        }
        let tax_year = request.tax_year;
        check_policy(plugin, &request.policy, &tax_year)?;
        check_currency(plugin, &request.fiat)?;
        let fiat = self
            .asset_by_code(request.fiat.as_str())?
            .ok_or_else(|| ReportExportError::UnregisteredFiat(request.fiat.as_str().to_owned()))?;
        let btc_code = match self.native_bitcoin_asset()? {
            Some(id) => self
                .asset(id)?
                .map_or_else(|| "BTC".to_owned(), |record| record.definition.code),
            None => "BTC".to_owned(),
        };
        let requirements = plugin.requirements();
        let datasets = PreparedDatasets::load(self, plugin, request, &btc_code, cancellation)?;
        let methods = if requirements.needs_gains_policy() {
            cost_methods(&request.policy, &tax_year)
        } else {
            Vec::new()
        };
        let control = CallControl::with_cancellation(cancellation.clone());
        let started = std::time::Instant::now();
        if plugin.is_streaming() {
            return self.render_streaming_report(
                plugin,
                request,
                RenderContext {
                    tax_year,
                    precision: fiat.definition.precision,
                    now,
                    btc_code: &btc_code,
                    methods,
                    datasets,
                    control: &control,
                    started,
                },
                cancellation,
            );
        }
        self.render_one_shot_report(
            plugin,
            request,
            RenderContext {
                tax_year,
                precision: fiat.definition.precision,
                now,
                btc_code: &btc_code,
                methods,
                datasets,
                control: &control,
                started,
            },
            cancellation,
        )
    }

    fn render_streaming_report(
        &self,
        plugin: &ReportPlugin,
        request: &ReportExportRequest,
        mut context: RenderContext<'_>,
        cancellation: &CancellationToken,
    ) -> Result<ExportedReport, ReportExportError> {
        let header = build_header(request, &mut context);
        let rendered = stream::render_streaming(
            self,
            plugin,
            request,
            &header,
            context.control,
            context.btc_code,
            cancellation,
        );
        let plugin_error = match &rendered {
            Err(ReportExportError::Plugin(error)) => Some(error),
            _ => None,
        };
        crate::logging::report_render(plugin.manifest().id(), context.started, plugin_error);
        let (output, networks) = rendered?;
        Ok(ExportedReport { output, networks })
    }

    fn render_one_shot_report(
        &self,
        plugin: &ReportPlugin,
        request: &ReportExportRequest,
        mut context: RenderContext<'_>,
        cancellation: &CancellationToken,
    ) -> Result<ExportedReport, ReportExportError> {
        let requirements = plugin.requirements();
        let networks: Vec<ReportNetwork> = if requirements.wants(ReportDataset::RealizedGains) {
            let range =
                GainsRange::try_new(Some(context.tax_year.start()), Some(context.tax_year.end()))
                    .map_err(RealizedGainsError::from)?;
            let receipts = self.realized_gains(
                &RealizedGainsRequest {
                    fiat: request.fiat.clone(),
                    policy: request.policy.clone(),
                    network: request.network.clone(),
                    read_limits: JournalReadLimits::default(),
                    range,
                    limits: request.limits,
                },
                cancellation,
            )?;
            receipts
                .iter()
                .map(|receipt| network(receipt, context.btc_code))
                .collect()
        } else {
            Vec::new()
        };
        let journal_entries = if requirements.wants(ReportDataset::JournalEntries) {
            Some(datasets::journal_entries(self, request, cancellation)?)
        } else {
            None
        };
        let exported = networks
            .iter()
            .map(|network| ExportedNetwork {
                network: network.network.clone(),
                status: network.status,
                rows: network.rows.len(),
            })
            .collect();
        let input = ReportRequest::from_header(build_header(request, &mut context))
            .with_networks(networks)
            .with_journal_entries(journal_entries);
        let rendered = plugin.render_with(&input, context.control);
        crate::logging::report_render(
            plugin.manifest().id(),
            context.started,
            rendered.as_ref().err(),
        );
        Ok(ExportedReport {
            output: rendered?,
            networks: exported,
        })
    }
}

fn build_header(request: &ReportExportRequest, context: &mut RenderContext<'_>) -> ReportHeader {
    ReportHeader::new(
        context.tax_year,
        request.fiat.as_str().to_owned(),
        context.precision,
        context.now.timestamp(),
    )
    .with_cost_methods(std::mem::take(&mut context.methods))
    .with_options(request.options.clone())
    .with_license(request.license.clone())
    .with_holdings(context.datasets.holdings.take())
    .with_balance_sheet(context.datasets.balance_sheet.take())
    .with_lightning_pnl(context.datasets.lightning_pnl.take())
}

struct PreparedDatasets {
    holdings: Option<Vec<clams_plugin_host::ReportHoldings>>,
    balance_sheet: Option<clams_plugin_host::ReportBalanceSheet>,
    lightning_pnl: Option<Vec<clams_plugin_host::ReportLightningPnl>>,
}

impl PreparedDatasets {
    fn load(
        read: &EngineRead<'_>,
        plugin: &ReportPlugin,
        request: &ReportExportRequest,
        btc_code: &str,
        cancellation: &CancellationToken,
    ) -> Result<Self, ReportExportError> {
        let requirements = plugin.requirements();
        let holdings = if requirements.wants(ReportDataset::Holdings) {
            Some(datasets::holdings(read, request, btc_code, cancellation)?)
        } else {
            None
        };
        let balance_sheet = if requirements.wants(ReportDataset::BalanceSheet) {
            Some(datasets::balance_sheet(read, request, cancellation)?)
        } else {
            None
        };
        let lightning_pnl = if requirements.wants(ReportDataset::LightningPnl) {
            Some(lightning_pnl::lightning_pnl(read, request, cancellation)?)
        } else {
            None
        };
        Ok(Self {
            holdings,
            balance_sheet,
            lightning_pnl,
        })
    }
}

struct RenderContext<'a> {
    tax_year: TaxYear,
    precision: u8,
    now: Timestamp,
    btc_code: &'a str,
    methods: Vec<CostMethod>,
    datasets: PreparedDatasets,
    control: &'a CallControl,
    started: std::time::Instant,
}

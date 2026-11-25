#![doc = r" Runs an installed report plugin over one tax year of the book's realized gains: refuses a gains policy in force in the year or options the plugin does not accept, reads the tax year from the plugin's start day in the gains policy's time zone, maps each row to the plugin's input and validates what it returns."]

mod datasets;
mod error;

use std::time::SystemTime;

use clams_ledger::{Amount, DateTime, ReportStatus, Utc, Zone};
use clams_lots::{CostMethod, GainsPolicy, PolicySchedule};
use clams_plugin_host::{
    License, PluginOption, ReportAcquisition, ReportConnection, ReportDataset, ReportNetwork,
    ReportOutput, ReportPlugin, ReportRequest, ReportRow, ReportUnusedDesignation,
};
use clams_rates::FiatCode;
use clams_reports::realized_gains::{GainsLimits, GainsRange};
use clams_reports::tax_year::TaxYear;
use clams_storage_sqlite::api::journal::JournalReadLimits;

pub use error::ReportExportError;

use crate::EngineRead;
use crate::lots::{
    RealizedGainsError, RealizedGainsReceipt, RealizedGainsRequest, RealizedGainsRow,
};

#[doc = r" One report to export: whose gains, for which tax year, and the license the plugin receives."]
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

#[doc = r" One network's part of an exported report."]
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
#[derive(Clone, Debug)]
pub struct ExportedReport {
    #[doc = r" The validated files and document."]
    pub output: ReportOutput,
    #[doc = r" Each network the plugin received, in order."]
    pub networks: Vec<ExportedNetwork>,
}

#[doc = r" One policy of a schedule, named by when it takes effect."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicyInForce(Option<DateTime<Utc>>);

impl std::fmt::Display for PolicyInForce {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(at) => write!(
                formatter,
                "the gains policy in force from {}",
                at.to_rfc3339()
            ),
            None => formatter.write_str("the first gains policy"),
        }
    }
}

#[doc = r" Refuses `schedule` unless `plugin`'s manifest accepts the cost method, selection scope and"]
#[doc = r" any loss deferral of every policy in force during `tax_year`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`ReportExportError::Method`] naming the cost methods the plugin accepts,"]
#[doc = r" [`ReportExportError::Scope`] naming the selection scopes it accepts, or"]
#[doc = r" [`ReportExportError::Deferral`], each naming the first policy refused."]
pub fn check_policy(
    plugin: &ReportPlugin,
    schedule: &PolicySchedule,
    tax_year: &TaxYear,
) -> Result<(), ReportExportError> {
    if !plugin.requirements().needs_gains_policy() {
        return Ok(());
    }
    schedule
        .in_force(tax_year.start(), tax_year.end())
        .try_for_each(|(from, policy)| check_one(plugin, PolicyInForce(from), policy))
}

#[doc = r" Refuses `fiat` when `plugin`'s manifest restricts `currencies` and omits it."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`ReportExportError::Currency`] naming the accepted currencies."]
pub fn check_currency(plugin: &ReportPlugin, fiat: &FiatCode) -> Result<(), ReportExportError> {
    let requirements = plugin.requirements();
    if requirements.accepts_currency(fiat.as_str()) {
        return Ok(());
    }
    Err(ReportExportError::Currency {
        plugin: plugin.manifest().id().clone(),
        currency: fiat.as_str().to_owned(),
        accepted: requirements.currencies().unwrap_or_default().join(", "),
    })
}

fn check_one(
    plugin: &ReportPlugin,
    which: PolicyInForce,
    policy: &GainsPolicy,
) -> Result<(), ReportExportError> {
    let requirements = plugin.requirements();
    let method = policy.method();
    if !requirements.accepts(method) {
        return Err(ReportExportError::Method {
            plugin: plugin.manifest().id().clone(),
            policy: which,
            method,
            accepted: requirements.cost_methods().join(", "),
        });
    }
    let scope = policy.scope();
    if !requirements.accepts_scope(scope) {
        return Err(ReportExportError::Scope {
            plugin: plugin.manifest().id().clone(),
            policy: which,
            scope,
            accepted: requirements
                .selection_scopes()
                .unwrap_or_default()
                .join(", "),
        });
    }
    if policy.deferral().is_some() && !requirements.accepts_loss_deferral() {
        return Err(ReportExportError::Deferral {
            plugin: plugin.manifest().id().clone(),
            policy: which,
        });
    }
    Ok(())
}

#[doc = r" Validates `NAME=VALUE` option choices against `plugin`'s declared options."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`ReportExportError::Options`] naming every declared option."]
pub fn check_options(
    plugin: &ReportPlugin,
    given: &[String],
) -> Result<Vec<PluginOption>, ReportExportError> {
    Ok(plugin.requirements().resolve_options(given)?)
}

#[doc = r" The tax year starting in `year` on `plugin`'s declared start day, in the time zone of the"]
#[doc = r" policy of `schedule` in force when that day starts in UTC."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`ReportExportError::TaxYear`] for an unsupported year."]
pub fn plugin_tax_year(
    plugin: &ReportPlugin,
    year: i32,
    schedule: &PolicySchedule,
) -> Result<TaxYear, ReportExportError> {
    let start = plugin.requirements().tax_year_start();
    let opening = TaxYear::try_new(year, start, Zone::utc())?.start();
    Ok(TaxYear::try_new(
        year,
        start,
        schedule.at(opening).time_zone(),
    )?)
}


fn qty_msat(quantity: Amount, context: &str) -> Result<u64, ReportExportError> {
    let refused = || ReportExportError::Quantity(context.to_owned());
    if quantity.precision() != 3 {
        return Err(refused());
    }
    u64::try_from(quantity.value().mantissa()).or(Err(refused()))
}

fn rate_fields(rate: &crate::lots::DisposalRate) -> (Option<String>, Option<String>) {
    match rate {
        crate::lots::DisposalRate::Applied { rate, .. } => (
            Some(rate.price().to_string()),
            Some(rate.source().as_str().to_owned()),
        ),
        crate::lots::DisposalRate::Journal
        | crate::lots::DisposalRate::Stale { .. }
        | crate::lots::DisposalRate::Missing { .. } => (None, None),
    }
}

fn report_row(row: &RealizedGainsRow) -> Result<ReportRow, ReportExportError> {
    let (rate_price, rate_source) = rate_fields(&row.rate);
    Ok(ReportRow {
        disposal_id: row.disposal_lot_id.clone(),
        acquisition: row
            .acquisition
            .as_ref()
            .map(|acquisition| ReportAcquisition {
                id: acquisition.lot_id.clone(),
                acquired_at: acquisition.at,
                evidence: acquisition.evidence.clone(),
            }),
        quantity_msat: qty_msat(row.quantity, &row.disposal_lot_id)?,
        disposed_at: row.disposal_at,
        leg: row.leg,
        proceeds: row.proceeds.clone(),
        cost_basis: row.cost_basis.clone(),
        gain: row.gain,
        status: row.status.as_str().to_owned(),
        settlement: row.settlement,
        matched_by: row.matched_by,
        designated_at: row.designated_at,
        connections: row
            .disposal_source
            .connections()
            .iter()
            .map(|connection| ReportConnection {
                id: connection.id.to_string(),
                label: connection.label.clone(),
            })
            .collect(),
        disallowed_loss: row.disallowed_loss,
        gross_proceeds: row.gross_proceeds.clone(),
        selling_expense: row.selling_expense,
        basis_adjustment: row.basis_adjustment,
        holding_period_start: row
            .acquisition
            .as_ref()
            .and_then(|acquisition| acquisition.holding_period_start),
        treatment: row.treatment,
        grandfathered: row.grandfathered,
        activity_kind: row.disposal_source.activity_kind().to_owned(),
        note: row.disposal_source.note().map(str::to_owned),
        rate_price,
        rate_source,
        portfolio: row.portfolio.clone(),
        cost_method: row.method,
        disposal_evidence: row.disposal_evidence.clone(),
        tags: row.disposal_source.tags().to_vec(),
    })
}

#[doc = r" The cost method of each policy in force during `tax_year`, in time order, each once."]
fn cost_methods(schedule: &PolicySchedule, tax_year: &TaxYear) -> Vec<CostMethod> {
    let mut methods: Vec<CostMethod> = Vec::new();
    for (_, policy) in schedule.in_force(tax_year.start(), tax_year.end()) {
        let method = policy.method();
        if !methods
            .iter()
            .any(|known| known.as_str() == method.as_str())
        {
            methods.push(method);
        }
    }
    methods
}

fn network(receipt: &RealizedGainsReceipt) -> Result<ReportNetwork, ReportExportError> {
    Ok(ReportNetwork {
        network: receipt.network.clone(),
        status: receipt.status,
        rows: receipt
            .rows()
            .iter()
            .map(report_row)
            .collect::<Result<_, _>>()?,
        fee_cost: receipt.fee_cost,
        disallowed_loss: receipt.disallowed_loss,
        rate_gap_disposals: receipt.rate_gap_disposals,
        provisional_disposals: receipt.provisional_disposals,
        history_gaps: receipt.history_gaps,
        opening_quantity_msat: qty_msat(receipt.summary.opening_quantity, &receipt.network)?,
        opening_basis: receipt.summary.opening_basis.clone(),
        acquired_quantity_msat: qty_msat(receipt.summary.acquired_quantity, &receipt.network)?,
        acquired_basis: receipt.summary.acquired_basis.clone(),
        closing_quantity_msat: qty_msat(receipt.summary.closing_quantity, &receipt.network)?,
        closing_basis: receipt.summary.closing_basis.clone(),
        unused_designations: receipt
            .unused_designations
            .iter()
            .map(|unused| ReportUnusedDesignation {
                disposal_id: unused.disposal_lot_id.clone(),
                leg: unused.leg,
                reason: unused.reason.as_str().to_owned(),
            })
            .collect(),
    })
}

impl EngineRead<'_> {
    #[doc = r" Computes the manifest-declared datasets of `request.tax_year` and renders them"]
    #[doc = r" through `plugin`, each row labelled with the plugin's holding-period terms."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`ReportExportError::Method`], [`ReportExportError::Scope`],"]
    #[doc = r" [`ReportExportError::Deferral`] or [`ReportExportError::Currency`] before any"]
    #[doc = r" computation when the plugin rejects the policy or currency, an unregistered currency,"]
    #[doc = r" a dataset failure, or the plugin's own failure or invalid output."]
    pub fn export_report(
        &self,
        plugin: &ReportPlugin,
        request: &ReportExportRequest,
    ) -> Result<ExportedReport, ReportExportError> {
        let tax_year = request.tax_year;
        check_policy(plugin, &request.policy, &tax_year)?;
        check_currency(plugin, &request.fiat)?;
        let fiat = self
            .asset_by_code(request.fiat.as_str())?
            .ok_or_else(|| ReportExportError::UnregisteredFiat(request.fiat.as_str().to_owned()))?;
        let requirements = plugin.requirements();
        let networks: Vec<ReportNetwork> = if requirements.wants(ReportDataset::RealizedGains) {
            let range = GainsRange::try_new(Some(tax_year.start()), Some(tax_year.end()))
                .map_err(RealizedGainsError::from)?;
            let receipts = self.realized_gains(&RealizedGainsRequest {
                fiat: request.fiat.clone(),
                policy: request.policy.clone(),
                network: request.network.clone(),
                read_limits: JournalReadLimits::default(),
                range,
                limits: request.limits,
            })?;
            receipts.iter().map(network).collect::<Result<_, _>>()?
        } else {
            Vec::new()
        };
        let holdings = if requirements.wants(ReportDataset::Holdings) {
            Some(datasets::holdings(self, request)?)
        } else {
            None
        };
        let balance_sheet = if requirements.wants(ReportDataset::BalanceSheet) {
            Some(datasets::balance_sheet(self, request)?)
        } else {
            None
        };
        let journal_entries = if requirements.wants(ReportDataset::JournalEntries) {
            Some(datasets::journal_entries(self, request)?)
        } else {
            None
        };
        let lightning_pnl = if requirements.wants(ReportDataset::LightningPnl) {
            Some(datasets::lightning_pnl(self, request)?)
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
        let input = ReportRequest {
            tax_year,
            currency: request.fiat.as_str().to_owned(),
            precision: fiat.definition.precision,
            cost_methods: if requirements.needs_gains_policy() {
                cost_methods(&request.policy, &tax_year)
            } else {
                Vec::new()
            },
            options: request.options.clone(),
            networks,
            license: request.license.clone(),
            now: DateTime::<Utc>::from(SystemTime::now()).timestamp(),
            holdings,
            balance_sheet,
            journal_entries,
            lightning_pnl,
        };
        let started = std::time::Instant::now();
        let rendered = plugin.render(&input);
        crate::logging::report_render(plugin.manifest().id(), started, rendered.as_ref().err());
        Ok(ExportedReport {
            output: rendered?,
            networks: exported,
        })
    }
}

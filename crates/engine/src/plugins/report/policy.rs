#![doc = "Validates report plugin policy, currency, options, and tax-year configuration."]

use clams_ledger::{Timestamp, Zone};
use clams_lots::{CostMethod, GainsPolicy, PolicySchedule};
use clams_plugin_host::{PluginOption, ReportPlugin};
use clams_rates::FiatCode;
use clams_reports::tax_year::TaxYear;

use super::ReportExportError;

#[doc = r" One policy of a schedule, named by when it takes effect."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicyInForce(Option<Timestamp>);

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
#[doc = r"# Errors"]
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
#[doc = r"# Errors"]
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
#[doc = r"# Errors"]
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

#[doc = r" The cost method of each policy in force during `tax_year`, in time order, each once."]
pub(super) fn cost_methods(schedule: &PolicySchedule, tax_year: &TaxYear) -> Vec<CostMethod> {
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

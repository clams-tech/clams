#![doc = r" What a report plugin's manifest asks of the host: the cost methods and selection scopes it accepts, whether it accepts loss deferral, the holding-period terms to label rows with, the day its tax year starts, the options it takes, and any Clams license it needs."]

use clams_lots::{CostMethod, SelectionScope, Threshold};
use clams_reports::holding_period::{HoldingPeriodError, HoldingPeriods, HoldingTerm};
use clams_reports::tax_year::TaxYearStart;
use serde::Deserialize;

use super::ManifestError;
use super::options::{self, OptionDeclaration, OptionError, PluginOption, RawOption};

#[doc = r" Most cost methods one report manifest may accept in `lot_methods`."]
pub const MAX_LOT_METHODS: usize = 16;
#[doc = r" The only license name: a Clams receipt for the tax year being reported."]
pub const CLAMS_TAX_YEAR_LICENSE: &str = "clams-tax-year";

#[doc = r" A license a report plugin needs before it renders."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum License {
    #[doc = r" A Clams receipt for the reported tax year, issued by the Clams account server."]
    ClamsTaxYear,
}

#[doc = r" The `[holding_period]` table as written."]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawHoldingPeriod {
    base: String,
    terms: Vec<RawTerm>,
}

#[doc = r" One `[[holding_period.terms]]` entry as written."]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTerm {
    label: String,
    held: String,
    length: u32,
    unit: String,
}

impl RawHoldingPeriod {
    fn parse(self) -> Result<HoldingPeriods, HoldingPeriodError> {
        let terms = self
            .terms
            .into_iter()
            .map(|term| -> Result<HoldingTerm, HoldingPeriodError> {
                Ok(HoldingTerm {
                    label: term.label.parse()?,
                    threshold: Threshold::try_new(
                        term.length,
                        term.unit.parse()?,
                        term.held.parse()?,
                    )?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        HoldingPeriods::try_new(self.base.parse()?, terms)
    }
}

#[doc = r" The report keys of a manifest as written."]
pub(super) struct RawReportKeys {
    pub(super) lot_methods: Option<Vec<String>>,
    pub(super) selection_scopes: Option<Vec<String>>,
    pub(super) loss_deferral: Option<bool>,
    pub(super) holding_period: Option<RawHoldingPeriod>,
    pub(super) tax_year_start: Option<String>,
    pub(super) options: Option<Vec<RawOption>>,
    pub(super) license: Option<String>,
}

#[doc = r" A report plugin's validated requirements."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportRequirements {
    plugin: String,
    cost_methods: Vec<&'static str>,
    selection_scopes: Option<Vec<&'static str>>,
    loss_deferral: bool,
    holding_periods: Option<HoldingPeriods>,
    tax_year_start: TaxYearStart,
    options: Vec<OptionDeclaration>,
    license: Option<License>,
}

#[doc = r" How a list of names in a report manifest is refused."]
struct NameRules {
    known: &'static [&'static str],
    most: usize,
    count: ManifestError,
    unknown: fn(String) -> ManifestError,
    repeated: fn(String) -> ManifestError,
}

#[doc = r" Validates a manifest list of 1 to `rules.most` distinct names from `rules.known`."]
fn known_names(names: Vec<String>, rules: NameRules) -> Result<Vec<&'static str>, ManifestError> {
    if names.is_empty() || names.len() > rules.most {
        return Err(rules.count);
    }
    let mut accepted: Vec<&'static str> = Vec::with_capacity(names.len());
    for name in names {
        let Some(known) = rules.known.iter().find(|known| **known == name) else {
            return Err((rules.unknown)(name));
        };
        if accepted.contains(known) {
            return Err((rules.repeated)(name));
        }
        accepted.push(known);
    }
    Ok(accepted)
}

fn cost_methods(lot_methods: Option<Vec<String>>) -> Result<Vec<&'static str>, ManifestError> {
    known_names(
        lot_methods.unwrap_or_default(),
        NameRules {
            known: &CostMethod::NAMES,
            most: MAX_LOT_METHODS,
            count: ManifestError::CostMethodCount,
            unknown: ManifestError::CostMethod,
            repeated: ManifestError::DuplicateCostMethod,
        },
    )
}

fn selection_scopes(
    scopes: Option<Vec<String>>,
) -> Result<Option<Vec<&'static str>>, ManifestError> {
    scopes
        .map(|scopes| {
            known_names(
                scopes,
                NameRules {
                    known: &SelectionScope::NAMES,
                    most: SelectionScope::NAMES.len(),
                    count: ManifestError::SelectionScopeCount,
                    unknown: ManifestError::SelectionScope,
                    repeated: ManifestError::DuplicateSelectionScope,
                },
            )
        })
        .transpose()
}

impl ReportRequirements {
    #[doc = r" Validates the report keys of plugin `plugin`'s manifest."]
    pub(super) fn parse(plugin: &str, keys: RawReportKeys) -> Result<Self, ManifestError> {
        let license = keys
            .license
            .map(|name| {
                if name == CLAMS_TAX_YEAR_LICENSE {
                    Ok(License::ClamsTaxYear)
                } else {
                    Err(ManifestError::License(name))
                }
            })
            .transpose()?;
        Ok(Self {
            plugin: plugin.to_owned(),
            cost_methods: cost_methods(keys.lot_methods)?,
            selection_scopes: selection_scopes(keys.selection_scopes)?,
            loss_deferral: keys.loss_deferral.unwrap_or_default(),
            holding_periods: keys
                .holding_period
                .map(RawHoldingPeriod::parse)
                .transpose()
                .map_err(ManifestError::HoldingPeriod)?,
            tax_year_start: keys
                .tax_year_start
                .map(|text| text.parse())
                .transpose()
                .map_err(ManifestError::TaxYearStart)?
                .unwrap_or_default(),
            options: options::declarations(keys.options).map_err(ManifestError::Options)?,
            license,
        })
    }

    #[doc = r" The names of the cost methods the plugin accepts reports computed with, in manifest order."]
    #[must_use]
    pub fn cost_methods(&self) -> &[&'static str] {
        &self.cost_methods
    }

    #[doc = r" Whether the plugin accepts a report whose gains policy uses `method`."]
    #[must_use]
    pub fn accepts(&self, method: CostMethod) -> bool {
        self.cost_methods.contains(&method.as_str())
    }

    #[doc = r" The names of the selection scopes the plugin accepts, in manifest order; `None` when it"]
    #[doc = r" accepts any."]
    #[must_use]
    pub fn selection_scopes(&self) -> Option<&[&'static str]> {
        self.selection_scopes.as_deref()
    }

    #[doc = r" Whether the plugin accepts a report whose gains policy selects lots within `scope`."]
    #[must_use]
    pub fn accepts_scope(&self, scope: SelectionScope) -> bool {
        self.selection_scopes
            .as_ref()
            .is_none_or(|scopes| scopes.contains(&scope.as_str()))
    }

    #[doc = r" Whether the plugin accepts a report whose gains policy defers losses, as its manifest's"]
    #[doc = r" `loss_deferral = true` says; absent or false refuses one."]
    #[must_use]
    pub const fn accepts_loss_deferral(&self) -> bool {
        self.loss_deferral
    }

    #[doc = r" The terms the host labels each row with; `None` when the plugin asks for none."]
    #[must_use]
    pub const fn holding_periods(&self) -> Option<&HoldingPeriods> {
        self.holding_periods.as_ref()
    }

    #[doc = r" The month and day the plugin's tax year starts on; January 1 unless it declares one."]
    #[must_use]
    pub const fn tax_year_start(&self) -> TaxYearStart {
        self.tax_year_start
    }

    #[doc = r" The options the plugin declares, in manifest order."]
    #[must_use]
    pub fn options(&self) -> &[OptionDeclaration] {
        &self.options
    }

    #[doc = r" Validates `NAME=VALUE` choices against the declared options, returning every declared"]
    #[doc = r" option that has a value, given or default, in manifest order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`OptionError`] for a malformed, unknown, repeated, missing or invalid option,"]
    #[doc = r" listing every declared option."]
    pub fn resolve_options(&self, given: &[String]) -> Result<Vec<PluginOption>, OptionError> {
        options::resolve(&self.plugin, &self.options, given)
    }

    #[doc = r" The license the plugin needs; `None` when it renders for anyone."]
    #[must_use]
    pub const fn license(&self) -> Option<License> {
        self.license
    }
}

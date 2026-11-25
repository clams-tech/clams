#![doc = r" What a report plugin's manifest asks of the host: datasets, accepted cost methods, selection scopes, currencies, default time zone, loss deferral, holding-period terms, tax-year start and options."]

use clams_ledger::Zone;
use clams_lots::{CostMethod, SelectionScope, Threshold};
use clams_reports::holding_period::{HoldingPeriodError, HoldingPeriods, HoldingTerm};
use clams_reports::tax_year::TaxYearStart;
use serde::Deserialize;

use super::ManifestError;
use super::options::{self, OptionDeclaration, OptionError, PluginOption, RawOption};

#[doc = r" Most cost methods one report manifest may accept in `lot_methods`."]
pub const MAX_LOT_METHODS: usize = 16;
#[doc = r" Most reporting currencies one report manifest may accept in `currencies`."]
pub const MAX_CURRENCIES: usize = 16;

#[doc = r" One Clams accounting dataset a report plugin can declare in `inputs`."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportDataset {
    #[doc = r" Realized capital gains rows and inventory summaries."]
    RealizedGains,
    #[doc = r" Year-end open lots and custody holdings."]
    Holdings,
    #[doc = r" Effective journal postings within the tax year."]
    JournalEntries,
    #[doc = r" Year-end native-asset balance sheet."]
    BalanceSheet,
    #[doc = r" Lightning node operating profit, capital and yield for the tax year."]
    LightningPnl,
}

impl ReportDataset {
    #[doc = r" Every valid `inputs` name, in canonical order."]
    pub const NAMES: [&'static str; 5] = [
        "realized_gains",
        "holdings",
        "journal_entries",
        "balance_sheet",
        "lightning_pnl",
    ];

    #[doc = r" The manifest name of this dataset."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RealizedGains => "realized_gains",
            Self::Holdings => "holdings",
            Self::JournalEntries => "journal_entries",
            Self::BalanceSheet => "balance_sheet",
            Self::LightningPnl => "lightning_pnl",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "realized_gains" => Some(Self::RealizedGains),
            "holdings" => Some(Self::Holdings),
            "journal_entries" => Some(Self::JournalEntries),
            "balance_sheet" => Some(Self::BalanceSheet),
            "lightning_pnl" => Some(Self::LightningPnl),
            _ => None,
        }
    }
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
    pub(super) inputs: Option<Vec<String>>,
    pub(super) currencies: Option<Vec<String>>,
    pub(super) default_time_zone: Option<String>,
    pub(super) lot_methods: Option<Vec<String>>,
    pub(super) selection_scopes: Option<Vec<String>>,
    pub(super) loss_deferral: Option<bool>,
    pub(super) holding_period: Option<RawHoldingPeriod>,
    pub(super) tax_year_start: Option<String>,
    pub(super) options: Option<Vec<RawOption>>,
}

#[doc = r" A report plugin's validated requirements."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportRequirements {
    plugin: String,
    inputs: Vec<ReportDataset>,
    currencies: Option<Vec<String>>,
    default_time_zone: Option<Zone>,
    cost_methods: Vec<&'static str>,
    selection_scopes: Option<Vec<&'static str>>,
    loss_deferral: bool,
    holding_periods: Option<HoldingPeriods>,
    tax_year_start: TaxYearStart,
    options: Vec<OptionDeclaration>,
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

fn parse_inputs(raw: Option<Vec<String>>) -> Result<Vec<ReportDataset>, ManifestError> {
    let Some(raw) = raw else {
        return Ok(vec![ReportDataset::RealizedGains]);
    };
    let names = known_names(
        raw,
        NameRules {
            known: &ReportDataset::NAMES,
            most: ReportDataset::NAMES.len(),
            count: ManifestError::InputDatasetCount,
            unknown: ManifestError::InputDataset,
            repeated: ManifestError::DuplicateInputDataset,
        },
    )?;
    names
        .into_iter()
        .map(|name| {
            ReportDataset::from_name(name)
                .ok_or_else(|| ManifestError::InputDataset(name.to_owned()))
        })
        .collect()
}

fn parse_currencies(raw: Option<Vec<String>>) -> Result<Option<Vec<String>>, ManifestError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.is_empty() || raw.len() > MAX_CURRENCIES {
        return Err(ManifestError::CurrencyCount);
    }
    let mut accepted: Vec<String> = Vec::with_capacity(raw.len());
    for code in raw {
        if code.len() != 3 || !code.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return Err(ManifestError::Currency(code));
        }
        if accepted.contains(&code) {
            return Err(ManifestError::DuplicateCurrency(code));
        }
        accepted.push(code);
    }
    Ok(Some(accepted))
}

fn cost_methods(
    lot_methods: Option<Vec<String>>,
    required: bool,
) -> Result<Vec<&'static str>, ManifestError> {
    if !required && lot_methods.is_none() {
        return Ok(Vec::new());
    }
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
        let inputs = parse_inputs(keys.inputs)?;
        let needs_lots = inputs.iter().any(|dataset| {
            matches!(
                dataset,
                ReportDataset::RealizedGains | ReportDataset::Holdings
            )
        });
        let default_time_zone = keys
            .default_time_zone
            .map(|zone| {
                zone.parse::<Zone>()
                    .map_err(|source| ManifestError::DefaultTimeZone { zone, source })
            })
            .transpose()?;
        Ok(Self {
            plugin: plugin.to_owned(),
            inputs,
            currencies: parse_currencies(keys.currencies)?,
            default_time_zone,
            cost_methods: cost_methods(keys.lot_methods, needs_lots)?,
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
        })
    }

    #[doc = r" The datasets this report plugin asks Clams to compute and pass, in manifest order."]
    #[must_use]
    pub fn inputs(&self) -> &[ReportDataset] {
        &self.inputs
    }

    #[doc = r" Whether this plugin requests `dataset`."]
    #[must_use]
    pub fn wants(&self, dataset: ReportDataset) -> bool {
        self.inputs.contains(&dataset)
    }

    #[doc = r" Whether this plugin requires a gains policy (`realized_gains` or `holdings`)."]
    #[must_use]
    pub fn needs_gains_policy(&self) -> bool {
        self.wants(ReportDataset::RealizedGains) || self.wants(ReportDataset::Holdings)
    }

    #[doc = r" The fiat currency codes this plugin accepts; `None` when any currency is accepted."]
    #[must_use]
    pub fn currencies(&self) -> Option<&[String]> {
        self.currencies.as_deref()
    }

    #[doc = r" Whether the plugin accepts reporting currency `code`."]
    #[must_use]
    pub fn accepts_currency(&self, code: &str) -> bool {
        self.currencies
            .as_ref()
            .is_none_or(|codes| codes.iter().any(|accepted| accepted == code))
    }

    #[doc = r" The jurisdiction's default reporting time zone, when declared."]
    #[must_use]
    pub const fn default_time_zone(&self) -> Option<Zone> {
        self.default_time_zone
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
}

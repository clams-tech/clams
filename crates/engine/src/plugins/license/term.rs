#![doc = r" Which license a command means: the one for a tax year, or the one for the period in force."]

use std::fmt;

use clams_journal::plugin::PluginId;
use clams_plugin_host::LicenseScope;
use clams_reports::tax_year::{FIRST_TAX_YEAR, LAST_TAX_YEAR, TaxYearError};

use super::LicenseFetchError;

#[doc = r" One license of a plugin."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LicenseTerm {
    #[doc = r" The license for the tax year starting in this year."]
    TaxYear(i32),
    #[doc = r" The license for the period in force when it was fetched."]
    Period,
}

impl LicenseTerm {
    #[doc = r" The license a fetch for `plugin` asks for: the tax year the user gave for a `tax-year`"]
    #[doc = r" scope, the period for a `period` scope."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`LicenseFetchError::TaxYearRequired`] when a `tax-year` scope has no year,"]
    #[doc = r" [`LicenseFetchError::TaxYear`] for a year outside the supported years, and"]
    #[doc = r" [`LicenseFetchError::TaxYearRefused`] when a `period` scope is given one."]
    pub fn requested(
        plugin: &PluginId,
        scope: LicenseScope,
        tax_year: Option<i32>,
    ) -> Result<Self, LicenseFetchError> {
        match scope {
            LicenseScope::TaxYear => match tax_year {
                Some(year) if (FIRST_TAX_YEAR..=LAST_TAX_YEAR).contains(&year) => {
                    Ok(Self::TaxYear(year))
                }
                Some(year) => Err(LicenseFetchError::TaxYear(TaxYearError::Year(year))),
                None => Err(LicenseFetchError::TaxYearRequired {
                    plugin: plugin.clone(),
                }),
            },
            LicenseScope::Period => match tax_year {
                Some(year) => Err(LicenseFetchError::TaxYearRefused {
                    plugin: plugin.clone(),
                    year,
                }),
                None => Ok(Self::Period),
            },
            _ => Ok(Self::Period),
        }
    }

    #[doc = r" The license a call of the plugin needs: the one for `tax_year` under a `tax-year` scope,"]
    #[doc = r" none when the call has no tax year, else the period license."]
    pub(super) const fn needed(scope: LicenseScope, tax_year: Option<i32>) -> Option<Self> {
        if matches!(scope, LicenseScope::TaxYear) {
            match tax_year {
                Some(year) => Some(Self::TaxYear(year)),
                None => None,
            }
        } else {
            Some(Self::Period)
        }
    }

    #[doc = r" The tax year the license covers; `None` for a period license."]
    #[must_use]
    pub const fn tax_year(self) -> Option<i32> {
        match self {
            Self::TaxYear(year) => Some(year),
            Self::Period => None,
        }
    }

    #[doc = r" The name its files share: `tax-year-<yyyy>` or `period`."]
    pub(super) fn file_stem(self) -> String {
        match self {
            Self::TaxYear(year) => format!("tax-year-{year}"),
            Self::Period => "period".to_owned(),
        }
    }
}

impl fmt::Display for LicenseTerm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TaxYear(year) => write!(formatter, "tax year {year}"),
            Self::Period => formatter.write_str("the current period"),
        }
    }
}

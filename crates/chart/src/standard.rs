#![doc = r" Standard chart versions and standard accounts."]

use crate::{
    Account, AccountId, AccountKind, ChartOfAccounts, DisplayLabel, MissingStandardAccountError,
    NormalBalance, Provenance, SemanticKey, StandardAccountDefinitionError, StandardAccountError,
};

#[doc = r" The initial format of Clams' opt-in standard chart."]
#[doc = r""]
#[doc = r" Pre-release changes update this baseline directly. Constructing a chart is"]
#[doc = r" pure and never upgrades persisted data."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum StandardChartVersion {
    #[doc = r" The first public standard chart."]
    V1,
}

impl StandardChartVersion {
    #[doc = r" Returns the stable numeric representation of this version."]
    #[must_use]
    pub const fn number(self) -> u32 {
        match self {
            Self::V1 => 1,
        }
    }
}

#[doc = r" The newest standard-chart version understood by this crate."]
pub const LATEST_STANDARD_CHART_VERSION: StandardChartVersion = StandardChartVersion::V1;

#[doc = r" A stable typed handle for an account supplied by the standard chart."]
#[doc = r""]
#[doc = r" Callers should use [`StandardAccount::id`] or [`StandardAccount::key`]"]
#[doc = r" rather than display labels. Wallet and connection identity is intentionally"]
#[doc = r" absent: it remains a posting dimension instead of multiplying accounts."]
#[doc = r""]
#[doc = r" Accounts are grouped by accounting class, which also fixes their kind."]
#[doc = r" [`StandardAccount::ALL`] keeps the version 1 declaration order."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum StandardAccount {
    #[doc = r" An account in the asset class."]
    Asset(AssetAccount),
    #[doc = r" An account in the liability class."]
    Liability(LiabilityAccount),
    #[doc = r" An account in the equity class."]
    Equity(EquityAccount),
    #[doc = r" An account in the income class."]
    Income(IncomeAccount),
    #[doc = r" An account in the expense class."]
    Expense(ExpenseAccount),
}

impl StandardAccount {
    #[doc = r" Returns the fixed RFC 4122 account identifier."]
    #[must_use]
    pub fn id(self) -> AccountId {
        AccountId::from_bytes_with_rfc4122_variant(self.id_value().to_be_bytes())
    }

    #[doc = r" Returns this account's accounting kind."]
    #[must_use]
    pub const fn kind(self) -> AccountKind {
        match self {
            Self::Asset(_) => AccountKind::Asset,
            Self::Liability(_) => AccountKind::Liability,
            Self::Equity(_) => AccountKind::Equity,
            Self::Income(_) => AccountKind::Income,
            Self::Expense(_) => AccountKind::Expense,
        }
    }

    #[doc = r" Returns this account's configured normal balance."]
    #[doc = r""]
    #[doc = r" Ambidextrous technical clearing accounts can temporarily cross zero;"]
    #[doc = r" normal balance is a presentation convention, not a posting restriction."]
    #[must_use]
    pub const fn normal_balance(self) -> NormalBalance {
        self.kind().conventional_normal_balance()
    }

    #[doc = r" Returns the typed parent handle, or `None` for one of the five roots."]
    #[must_use]
    pub const fn parent(self) -> Option<Self> {
        match self {
            Self::Asset(account) => account.parent(),
            Self::Liability(account) => account.parent(),
            Self::Equity(account) => account.parent(),
            Self::Income(account) => account.parent(),
            Self::Expense(account) => account.parent(),
        }
    }

    pub(crate) fn definition(self) -> Account {
        Account::new(
            self.id(),
            SemanticKey::for_standard(self),
            DisplayLabel::for_standard(self),
            self.kind(),
            self.normal_balance(),
            Provenance::System,
            self.parent().map(Self::id),
        )
    }
}

#[doc = r" Constructs a validated snapshot of the requested standard chart version."]
#[doc = r""]
#[doc = r" No standard accounts are implicitly added to caller-defined charts, and"]
#[doc = r" this function performs no I/O."]
#[must_use]
pub fn standard_chart(version: StandardChartVersion) -> ChartOfAccounts {
    ChartOfAccounts::from_standard(version)
}

#[doc = r" Validates the stable semantics of a caller-selected standard-account subset."]
#[doc = r""]
#[doc = r" The supplied chart may contain custom accounts and need not contain the full"]
#[doc = r" standard chart. Display labels and provenance remain caller-controlled; this"]
#[doc = r" boundary checks only the fixed identity, semantic key, kind, normal balance,"]
#[doc = r" and parent of each requested standard account."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`StandardAccountError`] for the first requested account that is"]
#[doc = r" absent or has a conflicting stable definition. Validation follows the"]
#[doc = r" caller's requested order."]
pub fn validate_standard_accounts(
    chart: &ChartOfAccounts,
    required: &[StandardAccount],
) -> Result<(), StandardAccountError> {
    for &expected in required {
        let account = chart
            .get(expected.id())
            .ok_or(MissingStandardAccountError {
                account_id: expected.id(),
                expected_key: expected.key(),
            })?;
        if account.key().as_str() != expected.key()
            || account.kind() != expected.kind()
            || account.normal_balance() != expected.normal_balance()
            || account.parent_id() != expected.parent().map(StandardAccount::id)
        {
            return Err(StandardAccountDefinitionError {
                account_id: expected.id(),
                expected_key: expected.key(),
                actual_key: account.key().as_str().to_owned(),
                expected_kind: expected.kind(),
                actual_kind: account.kind(),
                expected_normal_balance: expected.normal_balance(),
                actual_normal_balance: account.normal_balance(),
                expected_parent: expected.parent().map(StandardAccount::id),
                actual_parent: account.parent_id(),
            }
            .into());
        }
    }
    Ok(())
}

mod accounts;
mod catalogue;
mod identity;

pub use accounts::{AssetAccount, EquityAccount, ExpenseAccount, IncomeAccount, LiabilityAccount};

#![doc = r" Accounts, account kinds, normal balances and provenance."]

use clams_ledger::AccountId;

use crate::{DisplayLabel, SemanticKey};

#[doc = r" The five fundamental kinds in double-entry accounting."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AccountKind {
    #[doc = r" Resources controlled by the entity."]
    Asset,
    #[doc = r" Obligations owed by the entity."]
    Liability,
    #[doc = r" The residual interest in the entity after liabilities."]
    Equity,
    #[doc = r" Increases in economic benefit recognized as income."]
    Income,
    #[doc = r" Decreases in economic benefit recognized as expenses."]
    Expense,
}

impl AccountKind {
    #[doc = r" Returns the stable lowercase label for this kind."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Asset => "asset",
            Self::Liability => "liability",
            Self::Equity => "equity",
            Self::Income => "income",
            Self::Expense => "expense",
        }
    }

    #[doc = r" Returns the conventional normal balance for this kind."]
    #[doc = r""]
    #[doc = r" Callers may override this default when constructing contra accounts."]
    #[must_use]
    pub const fn conventional_normal_balance(self) -> NormalBalance {
        match self {
            Self::Asset | Self::Expense => NormalBalance::Debit,
            Self::Liability | Self::Equity | Self::Income => NormalBalance::Credit,
        }
    }
}

#[doc = r" The conventional side on which an account balance increases."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum NormalBalance {
    #[doc = r" The balance normally increases with debits."]
    Debit,
    #[doc = r" The balance normally increases with credits."]
    Credit,
}

impl NormalBalance {
    #[doc = r" Returns the stable lowercase label for this side."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Debit => "debit",
            Self::Credit => "credit",
        }
    }
}

#[doc = r" Describes where an account definition originated."]
#[doc = r""]
#[doc = r" Provenance is not an editing or deletion policy. Applications can apply"]
#[doc = r" policy to system and custom accounts without storing a separate, potentially"]
#[doc = r" contradictory `immutable` flag."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Provenance {
    #[doc = r" The account was supplied as part of a system chart."]
    System,
    #[doc = r" The account was defined by the user or embedding application."]
    Custom,
}

#[doc = r" A validated account definition within a chart of accounts."]
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Account {
    id: AccountId,
    key: SemanticKey,
    label: DisplayLabel,
    kind: AccountKind,
    normal_balance: NormalBalance,
    provenance: Provenance,
    parent_id: Option<AccountId>,
}

impl Account {
    #[doc = r" Constructs an account from independently validated values."]
    #[doc = r""]
    #[doc = r" Whole-chart relationships such as parent existence and ancestry are"]
    #[doc = r" validated by [`crate::ChartOfAccounts::try_new`]."]
    #[must_use]
    pub const fn new(
        id: AccountId,
        key: SemanticKey,
        label: DisplayLabel,
        kind: AccountKind,
        normal_balance: NormalBalance,
        provenance: Provenance,
        parent_id: Option<AccountId>,
    ) -> Self {
        Self {
            id,
            key,
            label,
            kind,
            normal_balance,
            provenance,
            parent_id,
        }
    }

    #[doc = r" Constructs an account using its kind's conventional normal balance."]
    #[doc = r""]
    #[doc = r" Use [`Account::new`] for contra accounts whose normal balance"]
    #[doc = r" intentionally differs from the conventional balance for their kind."]
    #[must_use]
    pub const fn new_conventional(
        id: AccountId,
        key: SemanticKey,
        label: DisplayLabel,
        kind: AccountKind,
        provenance: Provenance,
        parent_id: Option<AccountId>,
    ) -> Self {
        Self::new(
            id,
            key,
            label,
            kind,
            kind.conventional_normal_balance(),
            provenance,
            parent_id,
        )
    }

    #[doc = r" Returns the ledger identifier used by postings."]
    #[must_use]
    pub const fn id(&self) -> AccountId {
        self.id
    }

    #[doc = r" Returns the stable machine-readable key."]
    #[must_use]
    pub const fn key(&self) -> &SemanticKey {
        &self.key
    }

    #[doc = r" Returns the human-readable Unicode label."]
    #[must_use]
    pub const fn label(&self) -> &DisplayLabel {
        &self.label
    }

    #[doc = r" Returns the accounting kind."]
    #[must_use]
    pub const fn kind(&self) -> AccountKind {
        self.kind
    }

    #[doc = r" Returns the account's configured normal balance."]
    #[must_use]
    pub const fn normal_balance(&self) -> NormalBalance {
        self.normal_balance
    }

    #[doc = r" Returns the account's system or custom provenance."]
    #[must_use]
    pub const fn provenance(&self) -> Provenance {
        self.provenance
    }

    #[doc = r" Returns the parent account identifier, or `None` for a root."]
    #[must_use]
    pub const fn parent_id(&self) -> Option<AccountId> {
        self.parent_id
    }
}

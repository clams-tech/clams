#![doc = r" Balance sheet report and its per-asset totals."]

use clams_ledger::balances::NetBalance;

use crate::{AssetMetadata, account_balances::AccountBalancesReport};

#[doc = r" Exact native-unit statement totals for one asset."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceSheetAssetTotals {
    pub(super) asset: AssetMetadata,
    pub(super) assets: NetBalance,
    pub(super) liabilities: NetBalance,
    pub(super) equity: NetBalance,
    pub(super) unclosed_earnings: NetBalance,
    pub(super) total_equity: NetBalance,
    pub(super) total_liabilities_and_equity: NetBalance,
    pub(super) residual: NetBalance,
}

impl BalanceSheetAssetTotals {
    #[doc = r" Returns the asset identity, unit and precision for every total."]
    #[must_use]
    pub const fn asset(&self) -> &AssetMetadata {
        &self.asset
    }

    #[doc = r" Returns the raw-side net across direct asset accounts."]
    #[must_use]
    pub const fn assets(&self) -> NetBalance {
        self.assets
    }

    #[doc = r" Returns the raw-side net across direct liability accounts."]
    #[must_use]
    pub const fn liabilities(&self) -> NetBalance {
        self.liabilities
    }

    #[doc = r" Returns the raw-side net across direct equity accounts."]
    #[must_use]
    pub const fn equity(&self) -> NetBalance {
        self.equity
    }

    #[doc = r" Returns income plus expense actual nets not closed into equity."]
    #[must_use]
    pub const fn unclosed_earnings(&self) -> NetBalance {
        self.unclosed_earnings
    }

    #[doc = r" Returns equity accounts plus unclosed earnings on raw sides."]
    #[must_use]
    pub const fn total_equity(&self) -> NetBalance {
        self.total_equity
    }

    #[doc = r" Returns liabilities plus total equity on raw sides."]
    #[must_use]
    pub const fn total_liabilities_and_equity(&self) -> NetBalance {
        self.total_liabilities_and_equity
    }

    #[doc = r" Returns assets, liabilities, equity and unclosed earnings on raw sides."]
    #[doc = r""]
    #[doc = r" A zero residual demonstrates internal double-entry agreement for the"]
    #[doc = r" observed inputs; it does not establish that the inputs are complete."]
    #[must_use]
    pub const fn residual(&self) -> NetBalance {
        self.residual
    }
}

#[doc = r" Account audit rows plus sparse per-asset balance-sheet totals."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceSheetReport {
    pub(super) account_balances: AccountBalancesReport,
    pub(super) totals: Vec<BalanceSheetAssetTotals>,
}

impl BalanceSheetReport {
    #[doc = r" Returns the complete account projection, including income and expenses."]
    #[doc = r""]
    #[doc = r" Its cutoff, origin, coverage and status are authoritative for the"]
    #[doc = r" statement totals and remain inspectable even when incomplete or unknown."]
    #[must_use]
    pub const fn account_balances(&self) -> &AccountBalancesReport {
        &self.account_balances
    }

    #[doc = r" Returns sparse totals in ascending asset-ID order."]
    #[must_use]
    pub fn totals(&self) -> &[BalanceSheetAssetTotals] {
        &self.totals
    }
}

#![doc = r" Balance rows and per-account asset balances."]

use super::{
    AccountAssetKey, BalanceKey, BalanceOrigin, BalanceStatus, JournalCoverage, MovementTotals,
    NetBalance,
};
use crate::{Amount, AssetId};
use chrono::{DateTime, Utc};

#[doc = r" One concrete key's movements and observed net amount."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BalanceRow {
    pub(super) key: BalanceKey,
    pub(super) movements: MovementTotals,
    pub(super) opening: Option<NetBalance>,
    pub(super) observed_net: NetBalance,
}

impl BalanceRow {
    #[doc = r" Returns the concrete account, asset, and connection key."]
    #[must_use]
    pub const fn key(self) -> BalanceKey {
        self.key
    }

    #[doc = r" Returns raw movements in the selected journal window."]
    #[must_use]
    pub const fn movements(self) -> MovementTotals {
        self.movements
    }

    #[doc = r" Returns the known starting balance, or `None` for an unknown basis."]
    #[must_use]
    pub const fn opening(self) -> Option<NetBalance> {
        self.opening
    }

    #[doc = r" Returns the net derived from the known opening and supplied movements."]
    #[must_use]
    pub const fn observed_net(self) -> NetBalance {
        self.observed_net
    }
}

#[doc = r" One account and asset balance consolidated across connections."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountAssetBalance {
    pub(super) key: AccountAssetKey,
    pub(super) movements: MovementTotals,
    pub(super) opening: Option<NetBalance>,
    pub(super) observed_net: NetBalance,
}

impl AccountAssetBalance {
    #[doc = r" Returns the consolidated account and asset key."]
    #[must_use]
    pub const fn key(self) -> AccountAssetKey {
        self.key
    }

    #[doc = r" Returns raw movements consolidated across connections."]
    #[must_use]
    pub const fn movements(self) -> MovementTotals {
        self.movements
    }

    #[doc = r" Returns the known starting balance consolidated across connections."]
    #[must_use]
    pub const fn opening(self) -> Option<NetBalance> {
        self.opening
    }

    #[doc = r" Returns the observed net consolidated across connections."]
    #[must_use]
    pub const fn observed_net(self) -> NetBalance {
        self.observed_net
    }
}

#[doc = r" Per-asset trial totals across all concrete balances."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetTrialBalance {
    pub(super) asset_id: AssetId,
    pub(super) movements: MovementTotals,
    pub(super) observed_debits: Amount,
    pub(super) observed_credits: Amount,
}

impl AssetTrialBalance {
    #[doc = r" Returns the asset identifier."]
    #[must_use]
    pub const fn asset_id(self) -> AssetId {
        self.asset_id
    }

    #[doc = r" Returns raw journal movements for the asset."]
    #[must_use]
    pub const fn movements(self) -> MovementTotals {
        self.movements
    }

    #[doc = r" Returns the sum of observed net debit balances."]
    #[must_use]
    pub const fn observed_debits(self) -> Amount {
        self.observed_debits
    }

    #[doc = r" Returns the sum of observed net credit balances."]
    #[must_use]
    pub const fn observed_credits(self) -> Amount {
        self.observed_credits
    }
}

#[doc = r" Exact balance calculation output with caller-supplied provenance."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceProjection {
    pub(super) as_of: DateTime<Utc>,
    pub(super) origin: BalanceOrigin,
    pub(super) coverage: JournalCoverage,
    pub(super) status: BalanceStatus,
    pub(super) balances: Vec<BalanceRow>,
    pub(super) account_assets: Vec<AccountAssetBalance>,
    pub(super) trial_balances: Vec<AssetTrialBalance>,
}

impl BalanceProjection {
    #[doc = r" Returns the inclusive UTC query cutoff."]
    #[must_use]
    pub const fn as_of(&self) -> DateTime<Utc> {
        self.as_of
    }

    #[doc = r" Returns owned starting-position provenance."]
    #[must_use]
    pub const fn origin(&self) -> &BalanceOrigin {
        &self.origin
    }

    #[doc = r" Returns the caller's journal-coverage assertion."]
    #[must_use]
    pub const fn coverage(&self) -> JournalCoverage {
        self.coverage
    }

    #[doc = r" Returns whether the inputs establish absolute closing balances."]
    #[must_use]
    pub const fn status(&self) -> BalanceStatus {
        self.status
    }

    #[doc = r" Returns concrete rows in ascending account, asset, connection order."]
    #[doc = r""]
    #[doc = r" These observed quantities remain available with incomplete or unknown"]
    #[doc = r" inputs. Use [`Self::closing_balances`] for absolute closing positions."]
    #[must_use]
    pub fn balances(&self) -> &[BalanceRow] {
        &self.balances
    }

    #[doc = r" Returns absolute closing balances only when completeness is established."]
    #[must_use]
    pub fn closing_balances(&self) -> Option<&[BalanceRow]> {
        (self.status == BalanceStatus::Complete).then_some(self.balances.as_slice())
    }

    #[doc = r" Returns account and asset rows consolidated across connections."]
    #[doc = r""]
    #[doc = r" These observed quantities remain available with incomplete or unknown"]
    #[doc = r" inputs. Use [`Self::closing_account_asset_balances`] for absolute"]
    #[doc = r" consolidated closing positions."]
    #[must_use]
    pub fn account_asset_balances(&self) -> &[AccountAssetBalance] {
        &self.account_assets
    }

    #[doc = r" Returns consolidated closing balances only with complete input."]
    #[must_use]
    pub fn closing_account_asset_balances(&self) -> Option<&[AccountAssetBalance]> {
        (self.status == BalanceStatus::Complete).then_some(self.account_assets.as_slice())
    }

    #[doc = r" Returns per-asset trial totals in ascending asset order."]
    #[doc = r""]
    #[doc = r" The totals describe observed account positions even when input is"]
    #[doc = r" incomplete or unknown. Equal sides do not establish source completeness."]
    #[doc = r" Use [`Self::closing_trial_balances`] for absolute closing positions."]
    #[must_use]
    pub fn trial_balances(&self) -> &[AssetTrialBalance] {
        &self.trial_balances
    }

    #[doc = r" Returns trial totals of closing account balances only with complete input."]
    #[must_use]
    pub fn closing_trial_balances(&self) -> Option<&[AssetTrialBalance]> {
        (self.status == BalanceStatus::Complete).then_some(self.trial_balances.as_slice())
    }
}

#![doc = r" Building the balance sheet report."]

use std::collections::{BTreeMap, btree_map::Entry};

use clams_chart::{AccountKind, ChartOfAccounts};
use clams_ledger::{
    Amount, AssetId, EntrySide,
    balances::{BalanceProjection, NetBalance},
};

use crate::account_balances::{
    AccountBalanceMetadata, AccountBalanceOptions, build_account_balances_report,
};

use super::{
    BalanceSheetArithmetic, BalanceSheetAssetTotals, BalanceSheetError, BalanceSheetReport,
};

#[doc = r" Builds an exact native-asset balance sheet from a ledger projection."]
#[doc = r""]
#[doc = r" `projection` supplies amounts and completeness evidence, `chart` supplies"]
#[doc = r" account classification, `metadata` supplies asset/connection display facts,"]
#[doc = r" and `options` supplies account-report presentation and output bounds. The"]
#[doc = r" underlying account report validates those inputs before totals are built."]
#[doc = r""]
#[doc = r" Each direct account/asset position is accumulated exactly once. Inclusive"]
#[doc = r" subtree rows and connection alternatives are retained for audit but never"]
#[doc = r" contribute to totals. Income and expense positions remain in the account"]
#[doc = r" rows and combine into `unclosed_earnings`; no closing or equity entry is"]
#[doc = r" synthesized. Actual debit and credit sides are preserved, including contra"]
#[doc = r" and abnormal balances."]
#[doc = r""]
#[doc = r" Output is sparse in the projection's assets and bounded by `options`. Work"]
#[doc = r" after account projection is linear in its emitted account/asset rows with"]
#[doc = r" logarithmic insertion by distinct asset; totals are sorted by asset ID."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns account projection failures or contextual exact-arithmetic errors."]
#[doc = r" No partial report is returned."]
pub fn build_balance_sheet_report(
    projection: &BalanceProjection,
    chart: &ChartOfAccounts,
    metadata: &AccountBalanceMetadata,
    options: AccountBalanceOptions,
) -> Result<BalanceSheetReport, BalanceSheetError> {
    let account_balances = build_account_balances_report(projection, chart, metadata, options)?;
    let mut totals = BTreeMap::new();

    for account in account_balances.accounts() {
        for asset_row in account.assets() {
            let Some(direct) = asset_row.direct() else {
                continue;
            };
            let asset_id = asset_row.asset().id();
            let totals = match totals.entry(asset_id) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(empty_totals(
                    asset_row.asset().clone(),
                    direct.observed_net().amount(),
                )?),
            };
            totals.add(account.account().kind(), direct.observed_net(), asset_id)?;
        }
    }

    let totals = totals
        .into_iter()
        .map(|(asset_id, totals)| totals.finish(asset_id))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(BalanceSheetReport {
        account_balances,
        totals,
    })
}

fn empty_totals(
    asset: crate::AssetMetadata,
    representative: Amount,
) -> Result<BalanceSheetAssetTotals, BalanceSheetError> {
    let asset_id = asset.id();
    let zero = Amount::zero(representative.precision()).map_err(|source| {
        BalanceSheetError::Arithmetic {
            asset_id,
            operation: BalanceSheetArithmetic::Initialize,
            source,
        }
    })?;
    let zero = NetBalance::new(EntrySide::Debit, zero);
    Ok(BalanceSheetAssetTotals {
        asset,
        assets: zero,
        liabilities: zero,
        equity: zero,
        unclosed_earnings: zero,
        total_equity: zero,
        total_liabilities_and_equity: zero,
        residual: zero,
    })
}

impl BalanceSheetAssetTotals {
    fn add(
        &mut self,
        kind: AccountKind,
        net: NetBalance,
        asset_id: AssetId,
    ) -> Result<(), BalanceSheetError> {
        let (target, operation) = match kind {
            AccountKind::Asset => (&mut self.assets, BalanceSheetArithmetic::Assets),
            AccountKind::Liability => (&mut self.liabilities, BalanceSheetArithmetic::Liabilities),
            AccountKind::Equity => (&mut self.equity, BalanceSheetArithmetic::Equity),
            AccountKind::Income | AccountKind::Expense | _ => (
                &mut self.unclosed_earnings,
                BalanceSheetArithmetic::UnclosedEarnings,
            ),
        };
        *target = target
            .checked_add(net)
            .map_err(|source| BalanceSheetError::Arithmetic {
                asset_id,
                operation,
                source,
            })?;
        Ok(())
    }

    fn finish(mut self, asset_id: AssetId) -> Result<Self, BalanceSheetError> {
        self.total_equity = self
            .equity
            .checked_add(self.unclosed_earnings)
            .map_err(|source| BalanceSheetError::Arithmetic {
                asset_id,
                operation: BalanceSheetArithmetic::TotalEquity,
                source,
            })?;
        self.total_liabilities_and_equity = self
            .liabilities
            .checked_add(self.total_equity)
            .map_err(|source| BalanceSheetError::Arithmetic {
                asset_id,
                operation: BalanceSheetArithmetic::TotalLiabilitiesAndEquity,
                source,
            })?;
        self.residual = self
            .assets
            .checked_add(self.total_liabilities_and_equity)
            .map_err(|source| BalanceSheetError::Arithmetic {
                asset_id,
                operation: BalanceSheetArithmetic::Residual,
                source,
            })?;
        Ok(self)
    }
}

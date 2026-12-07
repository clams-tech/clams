#![doc = "Detects partial-coverage wallets and negative owned asset balances on a balance sheet."]

use std::collections::{BTreeMap, BTreeSet};

use clams_chart::ChartOfAccounts;
use clams_ledger::{
    AccountId, Amount, AssetId, ConnectionId, EntrySide,
    balances::{BalanceArithmetic, BalanceError, BalanceProjection, NetBalance},
};
use clams_reports::account_balances::AccountBalanceMetadata;

use super::{BalanceSheetReadError, networks::Partition};
use crate::{EngineRead, JournalSourceCoverage};

#[doc = "Why a network balance sheet is incomplete or needs attention."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalanceSheetWarningKind {
    #[doc = "An owned asset account carries a negative (credit-side) balance."]
    NegativeOwnedBalance,
    #[doc = "A contributing connection has partial or unknown sync coverage."]
    PartialSourceCoverage,
}

impl BalanceSheetWarningKind {
    #[doc = "Stable machine-readable identifier for this warning kind."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NegativeOwnedBalance => "negative_owned_balance",
            Self::PartialSourceCoverage => "partial_source_coverage",
        }
    }
}

#[doc = "Actionable incompleteness warning naming the affected wallet, reason, and next step."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalanceSheetWarning {
    #[doc = "Category of completeness warning."]
    pub kind: BalanceSheetWarningKind,
    #[doc = "Affected connection identity when scoped to a wallet or node."]
    pub connection_id: Option<ConnectionId>,
    #[doc = "Display label of the affected connection."]
    pub connection_label: Option<String>,
    #[doc = "Affected chart account identity when scoped to an account balance."]
    pub account_id: Option<AccountId>,
    #[doc = "Display label of the affected chart account."]
    pub account_label: Option<String>,
    #[doc = "Affected asset identity when scoped to an asset balance."]
    pub asset_id: Option<AssetId>,
    #[doc = "Display code of the affected asset."]
    pub asset_code: Option<String>,
    #[doc = "Exact magnitude of the negative balance when applicable."]
    pub amount: Option<Amount>,
    #[doc = "Human-readable explanation of what is incomplete or negative."]
    pub detail: String,
    #[doc = "Concrete CLI command or step to investigate or fix the gap."]
    pub next_action: String,
}

pub(super) fn partial_source_warnings(
    read: &EngineRead<'_>,
    partition: &Partition,
    metadata: &AccountBalanceMetadata,
) -> Result<Vec<BalanceSheetWarning>, BalanceSheetReadError> {
    let mut connections = BTreeSet::new();
    for movement in &partition.movements {
        connections.insert(movement.key.connection_id());
    }
    let mut warnings = Vec::new();
    for connection_id in connections {
        let coverage = crate::projection::process::connection_coverage(read, connection_id)?;
        if coverage == JournalSourceCoverage::Partial {
            let label = connection_label(metadata, connection_id);
            let target = quote_arg(&label);
            warnings.push(BalanceSheetWarning {
                kind: BalanceSheetWarningKind::PartialSourceCoverage,
                connection_id: Some(connection_id),
                connection_label: Some(label.clone()),
                account_id: None,
                account_label: None,
                asset_id: None,
                asset_code: None,
                amount: None,
                detail: format!(
                    "Wallet '{label}' has partial sync coverage; earlier history may be missing."
                ),
                next_action: format!(
                    "clams connection get {target} (check sync coverage or import missing history)"
                ),
            });
        }
    }
    Ok(warnings)
}

pub(super) fn negative_owned_balance_warnings(
    projection: &BalanceProjection,
    chart: &ChartOfAccounts,
    metadata: &AccountBalanceMetadata,
) -> Result<Vec<BalanceSheetWarning>, BalanceSheetReadError> {
    let owned = chart.owned_asset_accounts();
    let mut totals = BTreeMap::<(AccountId, ConnectionId, AssetId), NetBalance>::new();
    for row in projection.balances() {
        let key = row.key();
        if !owned.contains(&key.account_id()) {
            continue;
        }
        let group = (key.account_id(), key.connection_id(), key.asset_id());
        match totals.get_mut(&group) {
            Some(current) => {
                *current = current.checked_add(row.observed_net()).map_err(|source| {
                    BalanceError::Amount {
                        asset_id: key.asset_id(),
                        operation: BalanceArithmetic::Consolidation,
                        source,
                    }
                })?;
            }
            None => {
                totals.insert(group, row.observed_net());
            }
        }
    }
    let mut warnings = Vec::new();
    for ((account_id, connection_id, asset_id), net) in totals {
        if net.side() != Some(EntrySide::Credit) {
            continue;
        }
        let conn_label = connection_label(metadata, connection_id);
        let acct_label = chart.get(account_id).map_or_else(
            || account_id.to_string(),
            |account| account.label().as_str().to_owned(),
        );
        let asset_code = metadata
            .asset(asset_id)
            .map_or_else(|| asset_id.to_string(), |asset| asset.code().to_owned());
        let magnitude = net.amount();
        let target = quote_arg(&conn_label);
        warnings.push(BalanceSheetWarning {
                kind: BalanceSheetWarningKind::NegativeOwnedBalance,
                connection_id: Some(connection_id),
                connection_label: Some(conn_label.clone()),
                account_id: Some(account_id),
                account_label: Some(acct_label.clone()),
                asset_id: Some(asset_id),
                asset_code: Some(asset_code.clone()),
                amount: Some(magnitude),
                detail: format!(
                    "Wallet '{conn_label}' has a negative {asset_code} balance (-{}) in {acct_label}; earlier funding history or an opening balance is missing.",
                    magnitude.value()
                ),
                next_action: format!(
                    "clams connection get {target} (sync or import earlier history, or link missing incoming transfers)"
                ),
            });
    }
    Ok(warnings)
}

fn connection_label(metadata: &AccountBalanceMetadata, connection_id: ConnectionId) -> String {
    metadata
        .connection(connection_id)
        .map_or_else(|| connection_id.to_string(), |conn| conn.label().to_owned())
}

fn quote_arg(label: &str) -> String {
    if label.contains(char::is_whitespace) {
        format!("'{label}'")
    } else {
        label.to_owned()
    }
}

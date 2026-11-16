#![doc = r" Building the account balances report."]

use std::collections::{BTreeMap, btree_map::Entry};

use clams_chart::ChartOfAccounts;
use clams_ledger::{
    AccountId, AssetId, ConnectionId, Instrument,
    balances::{BalanceProjection, MovementTotals, NetBalance},
};

use super::{
    AccountAssetRow, AccountBalanceArithmetic, AccountBalanceError, AccountBalanceMetadata,
    AccountBalanceOptions, AccountBalanceRow, AccountBalancesReport, AccountConnectionRow,
    BalanceQuantities, ConnectionBreakdown,
};

#[doc = r" Builds a flat, exact account hierarchy from an existing ledger projection."]
#[doc = r""]
#[doc = r" Every referenced account and asset must exist, and asset precision must"]
#[doc = r" agree exactly. Unit names cannot establish whether upstream quantities were"]
#[doc = r" denominated correctly: callers must associate each asset ID consistently."]
#[doc = r" Connection metadata is required only when breakdown is included."]
#[doc = r""]
#[doc = r" Chart membership does not expand the original projection scope or establish"]
#[doc = r" coverage for additional sources. The caller must supply a consistent scope."]
#[doc = r""]
#[doc = r" Rows are sparse in assets, retain zero and opposite-normal balances, and"]
#[doc = r" preserve the projection's cutoff, origin, coverage and completeness. Account"]
#[doc = r" rows follow semantic-key order; assets and connections follow ID order."]
#[doc = r""]
#[doc = r" With `a` chart accounts, `k` consolidated keys, depth `d`, `c` concrete keys,"]
#[doc = r" and `r` emitted account/asset rows, work is"]
#[doc = r" `O(a log(a + 1) + k d log(r + a + 1) + c log(r + c + 1))` plus metadata"]
#[doc = r" lookups. Space is `O(a + r + c)` with included breakdown (`O(a + r)` omitted)."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns contextual missing-metadata/chart, precision or"]
#[doc = r" exact arithmetic errors. Failure never returns a partial report."]
pub fn build_account_balances_report(
    projection: &BalanceProjection,
    chart: &ChartOfAccounts,
    metadata: &AccountBalanceMetadata,
    options: AccountBalanceOptions,
) -> Result<AccountBalancesReport, AccountBalanceError> {
    let mut rows: BTreeMap<(AccountId, AssetId), AccountAssetRow> = BTreeMap::new();
    for balance in projection.account_asset_balances() {
        let key = balance.key();
        let account_id = key.account_id();
        let asset_id = key.asset_id();
        let mut account = chart
            .get(account_id)
            .ok_or(AccountBalanceError::MissingAccount {
                account_id,
                asset_id,
            })?;
        let asset = metadata
            .asset(asset_id)
            .ok_or(AccountBalanceError::MissingAsset {
                account_id,
                asset_id,
            })?;
        let actual = balance.observed_net().amount().precision();
        if asset.precision() != actual {
            return Err(AccountBalanceError::AssetPrecisionMismatch {
                account_id,
                asset_id,
                expected: asset.precision(),
                actual,
            });
        }
        let quantities = quantities(
            balance.movements(),
            balance.opening(),
            balance.observed_net(),
        );
        loop {
            let output_key = (account.id(), asset_id);
            match rows.entry(output_key) {
                Entry::Vacant(entry) => {
                    entry.insert(AccountAssetRow {
                        asset: asset.clone(),
                        direct: (account.id() == account_id).then_some(quantities),
                        subtree: quantities,
                        connections: Vec::new(),
                    });
                }
                Entry::Occupied(mut entry) => {
                    let row = entry.get_mut();
                    row.subtree = add_quantities(row.subtree, quantities, account.id(), asset_id)?;
                    if account.id() == account_id {
                        row.direct = Some(quantities);
                    }
                }
            }
            let Some(parent_id) = account.parent_id() else {
                break;
            };
            account = chart
                .get(parent_id)
                .ok_or(AccountBalanceError::MissingAccount {
                    account_id: parent_id,
                    asset_id,
                })?;
        }
    }
    if options.connection_breakdown != ConnectionBreakdown::Omit {
        add_connections(
            &mut rows,
            projection,
            metadata,
            options.connection_breakdown,
        )?;
    }
    let accounts = account_rows(rows, chart);
    Ok(AccountBalancesReport {
        as_of: projection.as_of(),
        origin: projection.origin().clone(),
        coverage: projection.coverage(),
        status: projection.status(),
        connection_breakdown: options.connection_breakdown,
        accounts,
    })
}

fn account_rows(
    rows: BTreeMap<(AccountId, AssetId), AccountAssetRow>,
    chart: &ChartOfAccounts,
) -> Vec<AccountBalanceRow> {
    let mut assets_by_account: BTreeMap<AccountId, Vec<AccountAssetRow>> = BTreeMap::new();
    for ((account_id, _), row) in rows {
        assets_by_account.entry(account_id).or_default().push(row);
    }
    chart
        .accounts()
        .map(|account| AccountBalanceRow {
            account: account.clone(),
            assets: assets_by_account.remove(&account.id()).unwrap_or_default(),
        })
        .collect()
}

#[doc = r" Sums concrete keys per connection, or per instrument, and attaches them to account/asset rows."]
#[doc = r" The ledger owner guarantees each concrete key has a consolidated row."]
fn add_connections(
    rows: &mut BTreeMap<(AccountId, AssetId), AccountAssetRow>,
    projection: &BalanceProjection,
    metadata: &AccountBalanceMetadata,
    breakdown: ConnectionBreakdown,
) -> Result<(), AccountBalanceError> {
    let mut breakdown_rows: BTreeMap<
        (AccountId, AssetId, ConnectionId, Option<Instrument>),
        BalanceQuantities,
    > = BTreeMap::new();
    for balance in projection.balances() {
        let key = balance.key();
        let account_id = key.account_id();
        let asset_id = key.asset_id();
        let instrument = (breakdown == ConnectionBreakdown::Instrument).then(|| key.instrument());
        let quantities = quantities(
            balance.movements(),
            balance.opening(),
            balance.observed_net(),
        );
        match breakdown_rows.entry((account_id, asset_id, key.connection_id(), instrument)) {
            Entry::Vacant(entry) => {
                entry.insert(quantities);
            }
            Entry::Occupied(mut entry) => {
                let total = add_quantities(*entry.get(), quantities, account_id, asset_id)?;
                entry.insert(total);
            }
        }
    }
    let mut connections_by_account_asset: BTreeMap<
        (AccountId, AssetId),
        Vec<AccountConnectionRow>,
    > = BTreeMap::new();
    for ((account_id, asset_id, connection_id, instrument), quantities) in breakdown_rows {
        let connection =
            metadata
                .connection(connection_id)
                .ok_or(AccountBalanceError::MissingConnection {
                    account_id,
                    asset_id,
                    connection_id,
                })?;
        connections_by_account_asset
            .entry((account_id, asset_id))
            .or_default()
            .push(AccountConnectionRow {
                connection: connection.clone(),
                instrument_label: instrument
                    .as_ref()
                    .and_then(|instrument| metadata.instrument_label(instrument))
                    .map(str::to_owned),
                instrument,
                quantities,
            });
    }
    for ((account_id, asset_id), row) in rows {
        row.connections = connections_by_account_asset
            .remove(&(*account_id, *asset_id))
            .unwrap_or_default();
    }
    Ok(())
}

const fn quantities(
    movements: MovementTotals,
    opening: Option<NetBalance>,
    observed_net: NetBalance,
) -> BalanceQuantities {
    BalanceQuantities {
        movement_debits: movements.debits(),
        movement_credits: movements.credits(),
        opening,
        observed_net,
    }
}

fn add_quantities(
    left: BalanceQuantities,
    right: BalanceQuantities,
    account_id: AccountId,
    asset_id: AssetId,
) -> Result<BalanceQuantities, AccountBalanceError> {
    let error = |operation, source| AccountBalanceError::Arithmetic {
        account_id,
        asset_id,
        operation,
        source,
    };
    Ok(BalanceQuantities {
        movement_debits: left
            .movement_debits
            .checked_add(right.movement_debits)
            .map_err(|source| error(AccountBalanceArithmetic::MovementDebit, source))?,
        movement_credits: left
            .movement_credits
            .checked_add(right.movement_credits)
            .map_err(|source| error(AccountBalanceArithmetic::MovementCredit, source))?,
        opening: match (left.opening, right.opening) {
            (Some(left), Some(right)) => Some(
                left.checked_add(right)
                    .map_err(|source| error(AccountBalanceArithmetic::Opening, source))?,
            ),
            _ => None,
        },
        observed_net: left
            .observed_net
            .checked_add(right.observed_net)
            .map_err(|source| error(AccountBalanceArithmetic::ObservedNet, source))?,
    })
}

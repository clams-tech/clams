#![doc = r" Text of balance origins, asset names, connection identities and the indented account tree shared by the balance reports."]

use std::collections::{BTreeMap, BTreeSet};

use clams_chart::NormalBalance;
use clams_ledger::{AccountId, Amount, balances::BalanceOrigin, balances::NetBalance};
use clams_reports::{
    AssetMetadata,
    account_balances::{AccountBalanceRow, AccountConnectionRow, BalanceQuantities},
};

use crate::args::report::BtcDisplayUnit;

#[doc = "The label of an account's own postings, shown beneath it where they differ from its subtree balance."]
pub(super) const OWN_POSTINGS: &str = "(own postings)";

#[doc = "Spaces each level of the account tree is indented by."]
const INDENT: usize = 2;

#[doc = "A breakdown row's identity: the connection label, a deleted mark and the instrument, by label where it has one."]
pub(super) fn connection_text(row: &AccountConnectionRow) -> String {
    let mut text = row.connection().label().to_owned();
    if row.connection().is_deleted() {
        text.push_str(" [deleted]");
    }
    if let Some(instrument) = row.instrument() {
        let reference = instrument.reference();
        let name = match (row.instrument_label(), reference.as_str()) {
            (Some(label), _) => format!(" {label}"),
            (None, "") => String::new(),
            (None, reference) => format!(" {reference}"),
        };
        text.push_str(" · ");
        text.push_str(instrument.kind().as_str());
        text.push_str(&name);
    }
    text
}

#[doc = "An asset's code, followed by its unit when the unit differs: `BTC (sat)`, `USD`."]
pub(super) fn asset_text(asset: &AssetMetadata) -> String {
    crate::display::asset_unit(asset.code(), asset.unit())
}

#[doc = "Whether `asset` is stored in satoshis at millisatoshi precision."]
pub(super) fn is_satoshi_asset(asset: &AssetMetadata) -> bool {
    asset.unit() == "sat" && asset.precision() == 3
}

#[doc = "Whether any satoshi-denominated quantity in `rows` carries non-zero millisatoshis."]
pub(super) fn rows_have_sub_satoshi(rows: &[AccountBalanceRow]) -> bool {
    rows.iter().any(|row| {
        row.assets()
            .iter()
            .filter(|asset| is_satoshi_asset(asset.asset()))
            .any(|asset| {
                quantities_have_sub_satoshi(asset.subtree())
                    || asset.direct().is_some_and(quantities_have_sub_satoshi)
                    || asset
                        .connections()
                        .iter()
                        .any(|conn| quantities_have_sub_satoshi(conn.quantities()))
            })
    })
}

fn quantities_have_sub_satoshi(quantities: BalanceQuantities) -> bool {
    crate::display::has_sub_satoshi(quantities.observed_net().amount())
        || crate::display::has_sub_satoshi(quantities.movement_debits())
        || crate::display::has_sub_satoshi(quantities.movement_credits())
        || quantities
            .opening()
            .is_some_and(|opening| crate::display::has_sub_satoshi(opening.amount()))
}

#[doc = "An asset's display label under `btc_unit`: `BTC` for BTC, `BTC (msat)` for msat, else `asset_text`."]
pub(super) fn asset_label(asset: &AssetMetadata, btc_unit: BtcDisplayUnit) -> String {
    match btc_unit {
        BtcDisplayUnit::Btc if is_satoshi_asset(asset) => asset.code().to_owned(),
        BtcDisplayUnit::Msat if is_satoshi_asset(asset) => {
            crate::display::asset_unit(asset.code(), "msat")
        }
        BtcDisplayUnit::Sat | BtcDisplayUnit::Msat | BtcDisplayUnit::Btc => asset_text(asset),
    }
}

#[doc = "Formats an unsigned exact amount in `asset`'s display unit."]
pub(super) fn asset_amount(
    value: Amount,
    asset: &AssetMetadata,
    btc_unit: BtcDisplayUnit,
) -> String {
    match btc_unit {
        BtcDisplayUnit::Btc if is_satoshi_asset(asset) => crate::display::btc_amount(value),
        BtcDisplayUnit::Msat if is_satoshi_asset(asset) => crate::display::msat_amount(value),
        BtcDisplayUnit::Sat | BtcDisplayUnit::Msat | BtcDisplayUnit::Btc => {
            crate::display::amount(value)
        }
    }
}

#[doc = "Formats a signed net balance relative to `normal` in `asset`'s display unit."]
pub(super) fn asset_balance(
    value: NetBalance,
    normal: NormalBalance,
    asset: &AssetMetadata,
    btc_unit: BtcDisplayUnit,
) -> String {
    match btc_unit {
        BtcDisplayUnit::Btc if is_satoshi_asset(asset) => {
            crate::display::signed_balance(value, normal, crate::display::btc_amount)
        }
        BtcDisplayUnit::Msat if is_satoshi_asset(asset) => {
            crate::display::signed_balance(value, normal, crate::display::msat_amount)
        }
        BtcDisplayUnit::Sat | BtcDisplayUnit::Msat | BtcDisplayUnit::Btc => {
            crate::display::balance(value, normal)
        }
    }
}

pub(super) fn origin_text(origin: &BalanceOrigin) -> String {
    match origin {
        BalanceOrigin::Inception => "inception (explicit known-zero opening)".to_owned(),
        BalanceOrigin::Opening { reference, as_of } => {
            format!(
                "opening snapshot {reference} at {}",
                crate::display::utc(*as_of)
            )
        }
        BalanceOrigin::Unknown | _ => "unknown opening position".to_owned(),
    }
}

#[doc = "Every account row in tree order with its depth: each parent before its subaccounts, siblings in report order."]
#[doc = "An account whose parent is not among `rows` is a root at depth 0."]
pub(super) fn tree(rows: &[AccountBalanceRow]) -> Vec<(&AccountBalanceRow, usize)> {
    let listed = rows
        .iter()
        .map(|row| row.account().id())
        .collect::<BTreeSet<_>>();
    let mut children = BTreeMap::<Option<AccountId>, Vec<&AccountBalanceRow>>::new();
    for row in rows {
        let parent = row
            .account()
            .parent_id()
            .filter(|parent| listed.contains(parent));
        children.entry(parent).or_default().push(row);
    }
    let mut pending = children
        .get(&None)
        .into_iter()
        .flatten()
        .rev()
        .map(|row| (*row, 0))
        .collect::<Vec<(&AccountBalanceRow, usize)>>();
    let mut ordered = Vec::with_capacity(rows.len());
    while let Some((row, depth)) = pending.pop() {
        ordered.push((row, depth));
        let subaccounts = children
            .get(&Some(row.account().id()))
            .into_iter()
            .flatten();
        pending.extend(
            subaccounts
                .rev()
                .map(|child| (*child, depth.saturating_add(1))),
        );
    }
    ordered
}

#[doc = "`text` indented `depth` levels."]
pub(super) fn indented(text: &str, depth: usize) -> String {
    let mut line = " ".repeat(depth.saturating_mul(INDENT));
    line.push_str(text);
    line
}

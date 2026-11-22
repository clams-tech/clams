#![doc = r" Text of balance origins, asset names, connection identities and the indented account tree shared by the balance reports."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{AccountId, balances::BalanceOrigin};
use clams_reports::{
    AssetMetadata,
    account_balances::{AccountBalanceRow, AccountConnectionRow},
};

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

pub(super) fn origin_text(origin: &BalanceOrigin) -> String {
    match origin {
        BalanceOrigin::Inception => "inception (explicit known-zero opening)".to_owned(),
        BalanceOrigin::Opening { reference, as_of } => {
            format!(
                "opening snapshot {reference} at {}",
                crate::display::utc(*as_of)
            )
        }
        BalanceOrigin::Unknown => "unknown opening position".to_owned(),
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

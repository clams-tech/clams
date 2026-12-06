#![doc = "Signed net owned-asset amounts for journal listings, detail views and metadata listings."]

use std::collections::BTreeMap;

use clams_chart::AccountKind;
use clams_engine::{EngineRead, adjusted_journal, api::journal::JournalEvent};
use clams_ledger::{Amount, AssetId, Decimal, EntrySide, JournalGroup};
use serde_json::{Value, json};

use super::cache::LabelCache;
use crate::storage::CliResult;

#[doc = "Net signed change in one asset across a journal's owned asset postings."]
pub(crate) struct NetAmount {
    pub(crate) asset_id: AssetId,
    pub(crate) asset_code: Option<String>,
    pub(crate) unit: Option<String>,
    pub(crate) signed_decimal: Decimal,
    pub(crate) signed_value: String,
    pub(crate) precision: u8,
    pub(crate) display: String,
}

#[doc = "Computes signed net owned-asset changes for one journal event."]
pub(crate) fn journal_net_amounts(
    read: &EngineRead<'_>,
    cache: &mut LabelCache,
    event: &JournalEvent,
) -> CliResult<Vec<NetAmount>> {
    let effective = adjusted_journal(event)?;
    net_amounts_from_group(read, cache, &effective)
}

#[doc = "Computes signed net owned-asset changes for an already-adjusted journal group."]
pub(crate) fn net_amounts_from_group(
    read: &EngineRead<'_>,
    cache: &mut LabelCache,
    effective: &JournalGroup,
) -> CliResult<Vec<NetAmount>> {
    let has_owned = effective
        .postings()
        .iter()
        .any(|posting| cache.is_owned_asset(posting.account_id()));
    let mut totals: BTreeMap<AssetId, (Decimal, Decimal, u8)> = BTreeMap::new();
    for posting in effective.postings() {
        let include = if has_owned {
            cache.is_owned_asset(posting.account_id())
        } else {
            cache.account(read, posting.account_id())?.kind == Some(AccountKind::Asset.as_str())
        };
        if !include {
            continue;
        }
        let amount = posting.amount();
        let entry = totals.entry(posting.asset_id()).or_insert((
            Decimal::ZERO,
            Decimal::ZERO,
            amount.precision(),
        ));
        match posting.side() {
            EntrySide::Debit => {
                entry.0 = entry
                    .0
                    .checked_add(amount.value())
                    .ok_or("net journal amount overflow")?;
                entry.1 = entry
                    .1
                    .checked_add(amount.value())
                    .ok_or("journal debit volume overflow")?;
            }
            EntrySide::Credit => {
                entry.0 = entry
                    .0
                    .checked_sub(amount.value())
                    .ok_or("net journal amount underflow")?;
            }
        }
    }
    let mut out = Vec::with_capacity(totals.len());
    for (asset_id, (net, debit, precision)) in totals {
        let asset = cache.asset(read, asset_id)?;
        let abs_amount = Amount::new(net.abs(), precision)?;
        let signed_value = if net.is_sign_negative() && !net.is_zero() {
            format!("-{abs_amount}")
        } else {
            abs_amount.to_string()
        };
        let unit_text = asset
            .unit
            .as_deref()
            .or(asset.code.as_deref())
            .unwrap_or(&asset.text);
        let display = if net.is_zero() && !debit.is_zero() {
            let transfer_amount = Amount::new(debit, precision)?;
            format!("{} {unit_text}", crate::display::amount(transfer_amount))
        } else if net.is_sign_negative() && !net.is_zero() {
            format!("-{} {unit_text}", crate::display::amount(abs_amount))
        } else if !net.is_zero() {
            format!("+{} {unit_text}", crate::display::amount(abs_amount))
        } else {
            format!("{} {unit_text}", crate::display::amount(abs_amount))
        };
        out.push(NetAmount {
            asset_id,
            asset_code: asset.code,
            unit: asset.unit,
            signed_decimal: net,
            signed_value,
            precision,
            display,
        });
    }
    Ok(out)
}

#[doc = "Joins formatted net amounts into one compact cell string."]
pub(crate) fn display_cell(amounts: &[NetAmount]) -> String {
    amounts
        .iter()
        .map(|item| item.display.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[doc = "Serializes net signed amounts into JSON objects."]
pub(crate) fn to_json(amounts: &[NetAmount]) -> Vec<Value> {
    amounts
        .iter()
        .map(|item| {
            json!({
                "asset_id": item.asset_id.to_string(),
                "asset_code": item.asset_code,
                "unit": item.unit,
                "value": item.signed_value,
                "precision": item.precision,
            })
        })
        .collect()
}

#![doc = "Environment-tier classification and cross-network consolidation helpers for balances and reports."]

pub(crate) mod history;

use std::collections::BTreeMap;

use clams_ledger::{Amount, Decimal};
use serde_json::{Value, json};

use crate::args::report::BtcDisplayUnit;
use crate::display::{amount, sat_amount};
use crate::storage::CliResult;

#[doc = "Compatible network environment tier that may be consolidated without mixing mainnet and test coins."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum NetworkTier {
    Mainnet,
    Testnet,
    Regtest,
}

impl NetworkTier {
    #[doc = "Stable lowercase JSON and display name for this environment tier."]
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet => "testnet",
            Self::Regtest => "regtest",
        }
    }
}

#[doc = "Classifies a report network label into its compatible environment tier."]
#[must_use]
pub(crate) fn tier_of(network: &str) -> NetworkTier {
    match network {
        "bitcoin" | "liquid" | "unscoped" => NetworkTier::Mainnet,
        "testnet" | "testnet4" | "signet" | "liquid-testnet" => NetworkTier::Testnet,
        _ => NetworkTier::Regtest,
    }
}

#[doc = "Worst-case status across consolidated networks (`unknown` > `partial` > `complete`)."]
#[must_use]
pub(crate) fn merge_status(left: &'static str, right: &'static str) -> &'static str {
    match (left, right) {
        ("unknown", _) | (_, "unknown") => "unknown",
        ("partial", _) | (_, "partial") => "partial",
        _ => "complete",
    }
}

pub(super) fn add_decimal(slot: &mut Decimal, delta: Decimal) -> CliResult<()> {
    *slot = slot
        .checked_add(delta)
        .ok_or("consolidated balance sum overflow")?;
    Ok(())
}

pub(super) fn asset_rows_json(
    map: &BTreeMap<(String, String, u8), Decimal>,
) -> CliResult<Vec<Value>> {
    map.iter()
        .map(|((code, unit, precision), value)| {
            Ok(json!({
                "code": code,
                "unit": unit,
                "value": signed_decimal_text(*value, *precision)?,
                "precision": precision,
            }))
        })
        .collect()
}

pub(crate) fn signed_decimal_text(value: Decimal, precision: u8) -> CliResult<String> {
    let abs = Amount::new(value.abs(), precision)?;
    if value.is_sign_negative() && !value.is_zero() {
        Ok(format!("-{abs}"))
    } else {
        Ok(abs.to_string())
    }
}

pub(crate) fn format_signed_unit(
    value: Decimal,
    unit: &str,
    precision: u8,
    btc_unit: BtcDisplayUnit,
) -> CliResult<String> {
    let abs = Amount::new(value.abs(), precision)?;
    let formatted = if unit == "sat" && precision == 3 {
        sat_amount(abs, btc_unit)
    } else {
        format!("{} {unit}", amount(abs))
    };
    if value.is_sign_negative() && !value.is_zero() {
        Ok(format!("-{formatted}"))
    } else {
        Ok(formatted)
    }
}

#[doc = "Rolls up generic JSON network objects (with a `network` string field) by environment tier for reports."]
pub(crate) fn summarize_network_entries(networks: &[Value]) -> Vec<Value> {
    let mut grouped = BTreeMap::<NetworkTier, Vec<String>>::new();
    for item in networks {
        if let Some(name) = item.get("network").and_then(Value::as_str) {
            grouped
                .entry(tier_of(name))
                .or_default()
                .push(name.to_owned());
        }
    }
    grouped
        .into_iter()
        .map(|(tier, names)| {
            json!({
                "tier": tier.as_str(),
                "networks": names,
            })
        })
        .collect()
}

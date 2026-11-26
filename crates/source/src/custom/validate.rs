#![doc = "Predicate and quote-asset validation helpers for Custom CSV mappings."]

use super::mapping::{amounts, btc, name, quote};
use super::{
    CustomAmountMapping, CustomAmountUnit, CustomCsvMapping, CustomExactPredicate,
    CustomMappingError, CustomQuoteAsset, MAX_CUSTOM_FIELD_BYTES, MAX_CUSTOM_PREDICATE_VALUES,
    MAX_CUSTOM_QUOTE_ASSETS,
};
use crate::Cause;
use clams_ledger::MAX_PRECISION;
use std::collections::BTreeSet;

const MAX_ASSET_CODE_BYTES: usize = 64;

pub(super) fn predicate(value: &CustomExactPredicate) -> Result<(), CustomMappingError> {
    name(&value.column)?;
    let count = usize::from(value.equals.is_some())
        .saturating_add(usize::from(value.not_equals.is_some()))
        .saturating_add(usize::from(value.one_of.is_some()))
        .saturating_add(usize::from(value.not_one_of.is_some()))
        .saturating_add(usize::from(value.non_empty.is_some()));
    if count != 1 {
        return Err(CustomMappingError::Invalid(
            "predicate must declare exactly one condition (equals, not_equals, one_of, not_one_of, or non_empty)",
        ));
    }
    if let Some(text) = value.equals.as_deref().or(value.not_equals.as_deref()) {
        check_field_bytes(text)?;
    }
    if let Some(list) = value.one_of.as_deref().or(value.not_one_of.as_deref()) {
        if list.is_empty() || list.len() > MAX_CUSTOM_PREDICATE_VALUES {
            return Err(CustomMappingError::Invalid("predicate value list"));
        }
        for item in list {
            check_field_bytes(item)?;
        }
    }
    Ok(())
}

fn check_field_bytes(text: &str) -> Result<(), CustomMappingError> {
    if text.len() > MAX_CUSTOM_FIELD_BYTES {
        return Err(CustomMappingError::Limit(
            "predicate bytes",
            Cause::Rejected,
        ));
    }
    Ok(())
}

pub(super) fn quote_assets(mapping: &CustomCsvMapping) -> Result<(), CustomMappingError> {
    if mapping.quote_asset.is_some() && !mapping.quote_assets.is_empty() {
        return Err(CustomMappingError::Invalid(
            "declare either quote_asset or quote_assets, not both",
        ));
    }
    if mapping.quote_assets.len() > MAX_CUSTOM_QUOTE_ASSETS {
        return Err(CustomMappingError::Invalid("quote_assets count"));
    }
    let declared = mapping.declared_quote_assets();
    let mut codes = BTreeSet::new();
    for asset in declared {
        validate_quote_asset(asset)?;
        if !codes.insert(asset.code.as_str()) {
            return Err(CustomMappingError::Invalid("duplicate quote asset code"));
        }
    }
    let mut used = BTreeSet::new();
    for amount in mapping
        .patterns
        .iter()
        .flat_map(|pattern| amounts(&pattern.event))
    {
        validate_amount_asset(mapping, amount, &codes, &mut used)?;
    }
    if !declared.is_empty() && used.len() != codes.len() {
        return Err(CustomMappingError::Invalid(
            "declared quote assets must be referenced by quote or quote_minor units",
        ));
    }
    Ok(())
}

fn validate_amount_asset<'a>(
    mapping: &'a CustomCsvMapping,
    amount: &'a CustomAmountMapping,
    declared: &BTreeSet<&str>,
    used: &mut BTreeSet<&'a str>,
) -> Result<(), CustomMappingError> {
    if amount.rounding.is_some() && amount.unit != CustomAmountUnit::Quote {
        return Err(CustomMappingError::Invalid(
            "rounding applies only to quote units",
        ));
    }
    if !quote(amount.unit) {
        if amount.asset.is_some() {
            return Err(CustomMappingError::Invalid(
                "asset selector applies only to quote or quote_minor units",
            ));
        }
        if !btc(amount.unit) && !declared.is_empty() {
            return Err(CustomMappingError::Invalid(
                "quote_asset requires quote or quote_minor units",
            ));
        }
        return Ok(());
    }
    if declared.is_empty() {
        return Err(CustomMappingError::Invalid(
            "quote or quote_minor units require quote_asset or quote_assets",
        ));
    }
    match (&mapping.quote_asset, &amount.asset) {
        (Some(single), None) => {
            used.insert(single.code.as_str());
        }
        (Some(single), Some(code)) if code == &single.code => {
            used.insert(single.code.as_str());
        }
        (Some(_), Some(_)) => {
            return Err(CustomMappingError::Invalid(
                "amount asset must match declared quote_asset",
            ));
        }
        (None, None) => {
            return Err(CustomMappingError::Invalid(
                "quote_assets requires an explicit asset code on each quote amount",
            ));
        }
        (None, Some(code)) => {
            if !declared.contains(code.as_str()) {
                return Err(CustomMappingError::Invalid(
                    "amount asset is not declared in quote_assets",
                ));
            }
            used.insert(code.as_str());
        }
    }
    Ok(())
}

fn validate_quote_asset(asset: &CustomQuoteAsset) -> Result<(), CustomMappingError> {
    if !is_canonical_quote_code(&asset.code) || asset.precision > MAX_PRECISION {
        return Err(CustomMappingError::Invalid("quote asset code or precision"));
    }
    Ok(())
}

fn is_canonical_quote_code(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ASSET_CODE_BYTES
        && value != "BTC"
        && value.bytes().all(|byte| {
            byte.is_ascii_uppercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

pub(super) fn uses_quote_minor(mapping: &CustomCsvMapping, code: &str) -> bool {
    mapping
        .patterns
        .iter()
        .flat_map(|pattern| amounts(&pattern.event))
        .any(|amount| {
            amount.unit == CustomAmountUnit::QuoteMinor
                && mapping
                    .quote_asset_for(amount)
                    .is_some_and(|quote| quote.code == code)
        })
}

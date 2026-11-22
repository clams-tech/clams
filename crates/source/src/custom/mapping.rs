#![doc = "Custom CSV column mapping decoding."]
use super::{
    CustomAmountMapping, CustomAmountSelector, CustomAmountSign, CustomAmountUnit,
    CustomColumnSelector, CustomCsvMapping, CustomEventMapping, CustomMappingError,
    MAX_CUSTOM_FIELD_BYTES, MAX_CUSTOM_MAPPING_BYTES, MAX_CUSTOM_PATTERNS,
    MAX_CUSTOM_PREDICATES_PER_PATTERN, MAX_CUSTOM_STREAM_ID_BYTES,
};
use crate::Cause;
use crate::csv_mapping::{StatementMapping, decode_statement_mapping, validate_layouts};
use clams_ledger::{MAX_PRECISION, is_fiat_currency_code};
use std::collections::BTreeSet;
use std::io::{self, Write};

const MAX_NAME_BYTES: usize = 128;

#[doc = r" Decodes and validates one strict bounded Custom mapping JSON document."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed error for excessive bytes, malformed JSON, unknown fields,"]
#[doc = r" or contradictory mapping semantics."]
pub fn decode_custom_mapping(bytes: &[u8]) -> Result<CustomCsvMapping, CustomMappingError> {
    let StatementMapping::Custom(mapping) = decode_statement_mapping(bytes)? else {
        return Err(CustomMappingError::Invalid(
            "expected a managed Custom or exchange mapping",
        ));
    };
    Ok(mapping)
}

impl CustomCsvMapping {
    #[doc = r" Validates identity, selector, pattern, asset-unit, and aggregate bounds."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a typed mapping error when any v1 invariant is violated."]
    pub fn validate(&self) -> Result<(), CustomMappingError> {
        stream(&self.stream_id)?;
        selector(&self.source_id)?;
        selector(&self.timestamp.selector)?;
        if self.patterns.is_empty() || self.patterns.len() > MAX_CUSTOM_PATTERNS {
            return Err(invalid("patterns"));
        }
        self.validate_quote_asset()?;
        let mut names = BTreeSet::new();
        for pattern in &self.patterns {
            name(&pattern.name)?;
            if !names.insert(pattern.name.as_str()) {
                return Err(invalid("duplicate pattern name"));
            }
            if pattern.all_of.len() > MAX_CUSTOM_PREDICATES_PER_PATTERN
                || (pattern.all_of.is_empty() && self.patterns.len() != 1)
            {
                return Err(invalid("pattern predicates"));
            }
            let mut columns = BTreeSet::new();
            for predicate in &pattern.all_of {
                name(&predicate.column)?;
                if predicate.equals.len() > MAX_CUSTOM_FIELD_BYTES {
                    return Err(CustomMappingError::Limit(
                        "predicate bytes",
                        Cause::Rejected,
                    ));
                }
                if !columns.insert(predicate.column.as_str()) {
                    return Err(invalid("duplicate predicate column"));
                }
            }
            event(&pattern.event)?;
        }
        self.validate_layouts()?;
        check_mapping_size(self)
    }

    fn validate_layouts(&self) -> Result<(), CustomMappingError> {
        if self.layouts.is_empty() {
            return Ok(());
        }
        validate_layouts(&self.layouts)?;
        let columns = self.referenced_columns();
        for layout in &self.layouts {
            if columns
                .iter()
                .any(|column| !layout.columns.contains_key(*column))
            {
                return Err(invalid("CSV layout missing event selector"));
            }
        }
        Ok(())
    }

    #[doc = "Whether the book's quote scale preserves the mapping's units. Decimal quotes can be read at a smaller scale when the amount fits exactly."]
    #[must_use]
    pub fn accepts_quote_precision(&self, precision: u8) -> bool {
        let Some(quote) = &self.quote_asset else {
            return false;
        };
        precision == quote.precision
            || (precision < quote.precision
                && !self
                    .patterns
                    .iter()
                    .flat_map(|pattern| amounts(&pattern.event))
                    .any(|amount| amount.unit == CustomAmountUnit::QuoteMinor))
    }

    fn validate_quote_asset(&self) -> Result<(), CustomMappingError> {
        let mut units = self
            .patterns
            .iter()
            .flat_map(|pattern| amounts(&pattern.event))
            .map(|amount| amount.unit)
            .filter(|unit| !btc(*unit));
        if let Some(asset) = &self.quote_asset {
            if !is_fiat_currency_code(&asset.code) || asset.precision > MAX_PRECISION {
                return Err(invalid("quote asset code or precision"));
            }
            if units.next().is_none_or(|unit| !quote(unit)) || !units.all(quote) {
                return Err(invalid("quote_asset requires quote or quote_minor units"));
            }
        } else if units.any(quote) {
            return Err(invalid("quote or quote_minor units require quote_asset"));
        }
        Ok(())
    }

    pub(super) fn referenced_columns(&self) -> Vec<&str> {
        let mut columns = BTreeSet::from([
            self.source_id.column.as_str(),
            self.timestamp.selector.column.as_str(),
        ]);
        for pattern in &self.patterns {
            for predicate in &pattern.all_of {
                columns.insert(&predicate.column);
            }
            for mapping in amounts(&pattern.event) {
                if let CustomAmountSelector::Column(value) = &mapping.selector {
                    columns.insert(&value.column);
                }
            }
        }
        columns.into_iter().collect()
    }
}

fn stream(value: &str) -> Result<(), CustomMappingError> {
    if value.is_empty()
        || value.len() > MAX_CUSTOM_STREAM_ID_BYTES
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
    {
        return Err(invalid("stream identity"));
    }
    Ok(())
}

fn name(value: &str) -> Result<(), CustomMappingError> {
    if value.is_empty()
        || value.len() > MAX_NAME_BYTES
        || value.trim() != value
        || value.chars().any(char::is_control)
    {
        return Err(invalid("name"));
    }
    Ok(())
}

fn selector(value: &CustomColumnSelector) -> Result<(), CustomMappingError> {
    name(&value.column)
}

fn event(value: &CustomEventMapping) -> Result<(), CustomMappingError> {
    if !matches!(value, CustomEventMapping::PairedTradeLeg { .. })
        && amounts(value)
            .iter()
            .any(|amount| amount.sign == super::CustomAmountSign::Signed)
    {
        return Err(invalid("signed amount requires a paired trade"));
    }
    match value {
        CustomEventMapping::Ignore => {}
        CustomEventMapping::ManagedMovement { movement, amount } => {
            principal(amount)?;
            if movement.is_bitcoin() != btc(amount.unit) {
                return Err(invalid("managed movement units"));
            }
        }
        CustomEventMapping::PairedTradeLeg { amount, fee } => {
            if amount.sign != super::CustomAmountSign::Signed || !same_family(amount.unit, fee.unit)
            {
                return Err(invalid(
                    "paired trade requires a signed principal and same-asset fee",
                ));
            }
            principal(amount)?;
            fee_mapping(fee)?;
        }
        CustomEventMapping::ManagedDeposit {
            gross_principal,
            fee,
        }
        | CustomEventMapping::ManagedWithdrawal {
            principal_excluding_fee: gross_principal,
            fee,
        } => {
            principal(gross_principal)?;
            fee_mapping(fee)?;
            if !btc(gross_principal.unit) || !btc(fee.unit) {
                return Err(invalid("managed transfer units"));
            }
        }
        CustomEventMapping::ManagedTrade {
            gross_sold,
            gross_bought,
            fee,
        } => {
            principal(gross_sold)?;
            principal(gross_bought)?;
            fee_mapping(fee)?;
            if btc(gross_sold.unit) == btc(gross_bought.unit)
                || (!same_family(fee.unit, gross_sold.unit)
                    && !same_family(fee.unit, gross_bought.unit))
            {
                return Err(invalid("managed trade units"));
            }
        }
    }
    Ok(())
}

fn principal(value: &CustomAmountMapping) -> Result<(), CustomMappingError> {
    match &value.selector {
        CustomAmountSelector::Column(selector_value) => selector(selector_value),
        CustomAmountSelector::LiteralZero => Err(invalid("principal literal")),
    }
}

fn fee_mapping(value: &CustomAmountMapping) -> Result<(), CustomMappingError> {
    if value.sign == super::CustomAmountSign::Signed {
        return Err(invalid(
            "signed fees require an explicit charge or rebate rule",
        ));
    }
    match &value.selector {
        CustomAmountSelector::Column(selector_value) => selector(selector_value),
        CustomAmountSelector::LiteralZero if value.sign == CustomAmountSign::Unsigned => Ok(()),
        CustomAmountSelector::LiteralZero => Err(invalid("literal zero sign")),
    }
}

pub(super) fn amounts(value: &CustomEventMapping) -> Vec<&CustomAmountMapping> {
    match value {
        CustomEventMapping::Ignore => Vec::new(),
        CustomEventMapping::ManagedMovement { amount, .. } => vec![amount],
        CustomEventMapping::PairedTradeLeg { amount, fee } => vec![amount, fee],
        CustomEventMapping::ManagedDeposit {
            gross_principal,
            fee,
        }
        | CustomEventMapping::ManagedWithdrawal {
            principal_excluding_fee: gross_principal,
            fee,
        } => vec![gross_principal, fee],
        CustomEventMapping::ManagedTrade {
            gross_sold,
            gross_bought,
            fee,
        } => vec![gross_sold, gross_bought, fee],
    }
}

pub(super) const fn btc(unit: CustomAmountUnit) -> bool {
    matches!(
        unit,
        CustomAmountUnit::Btc | CustomAmountUnit::Sat | CustomAmountUnit::Msat
    )
}

const fn quote(unit: CustomAmountUnit) -> bool {
    matches!(unit, CustomAmountUnit::Quote | CustomAmountUnit::QuoteMinor)
}

const fn same_family(left: CustomAmountUnit, right: CustomAmountUnit) -> bool {
    btc(left) == btc(right)
}

pub(crate) fn check_mapping_size(value: &impl serde::Serialize) -> Result<(), CustomMappingError> {
    let mut writer = BoundedWriter::new(MAX_CUSTOM_MAPPING_BYTES);
    serde_json::to_writer(&mut writer, value)
        .map_err(|error| CustomMappingError::Limit("bytes", Cause::from(error)))
}

struct BoundedWriter {
    bytes: usize,
    maximum: usize,
}

impl BoundedWriter {
    const fn new(maximum: usize) -> Self {
        Self { bytes: 0, maximum }
    }
}

impl Write for BoundedWriter {
    fn write(&mut self, value: &[u8]) -> io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(value.len())
            .filter(|total| *total <= self.maximum)
            .ok_or_else(|| io::Error::other("Custom mapping exceeds bound"))?;
        Ok(value.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

const fn invalid(message: &'static str) -> CustomMappingError {
    CustomMappingError::Invalid(message)
}

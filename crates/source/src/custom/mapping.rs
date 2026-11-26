#![doc = "Custom CSV column mapping decoding."]
use super::{
    CustomAmountMapping, CustomAmountSelector, CustomAmountSign, CustomAmountUnit,
    CustomColumnSelector, CustomCsvMapping, CustomEventMapping, CustomMappingError,
    CustomMovementKind, CustomQuoteAsset, CustomTimestampEncoding, MAX_CUSTOM_MAPPING_BYTES,
    MAX_CUSTOM_PATTERNS, MAX_CUSTOM_PREDICATES_PER_PATTERN, MAX_CUSTOM_STREAM_ID_BYTES, validate,
};
use crate::Cause;
use crate::csv_mapping::{
    CsvColumn, CsvLayout, StatementMapping, decode_statement_mapping, validate_layouts,
};
use clams_ledger::MAX_PRECISION;
use std::collections::BTreeSet;
use std::io::{self, Write};

const MAX_NAME_BYTES: usize = 128;

#[doc = r" Decodes and validates one strict bounded Custom mapping JSON document."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a typed error for excessive bytes, malformed JSON, unknown fields,"]
#[doc = r" unsupported schema versions, or contradictory mapping semantics."]
pub fn decode_custom_mapping(bytes: &[u8]) -> Result<CustomCsvMapping, CustomMappingError> {
    let StatementMapping::Custom(mapping) = decode_statement_mapping(bytes)? else {
        return Err(CustomMappingError::Invalid(
            "expected a managed Custom or exchange mapping",
        ));
    };
    Ok(mapping)
}

impl CustomCsvMapping {
    #[doc = r" Validates schema version, identity, selector, pattern, asset-unit, and aggregate bounds."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a typed mapping error when any invariant is violated."]
    pub fn validate(&self) -> Result<(), CustomMappingError> {
        self.version.check_supported()?;
        stream(&self.stream_id)?;
        selector(&self.source_id)?;
        selector(&self.timestamp.selector)?;
        if self.patterns.is_empty() || self.patterns.len() > MAX_CUSTOM_PATTERNS {
            return Err(invalid("patterns"));
        }
        validate::quote_assets(self)?;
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
                validate::predicate(predicate)?;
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
            self.check_transformed_timestamp(layout)?;
        }
        Ok(())
    }

    fn check_transformed_timestamp(&self, layout: &CsvLayout) -> Result<(), CustomMappingError> {
        let transform = match layout.columns.get(&self.timestamp.selector.column) {
            Some(
                CsvColumn::Column { transform, .. }
                | CsvColumn::Join { transform, .. }
                | CsvColumn::FirstNonEmpty { transform, .. },
            ) => transform,
            Some(CsvColumn::Literal { .. } | CsvColumn::Composite { .. }) | None => return Ok(()),
        };
        if transform.yields_timestamp()
            && self.timestamp.encoding != CustomTimestampEncoding::Rfc3339
        {
            return Err(invalid(
                "timestamp.encoding must be rfc3339 because the timestamp layout column has a timestamp transform, which outputs RFC 3339",
            ));
        }
        Ok(())
    }

    #[doc = "Returns the mapping's declared quote assets, whether single or multiple."]
    #[must_use]
    pub fn declared_quote_assets(&self) -> &[CustomQuoteAsset] {
        if let Some(single) = &self.quote_asset {
            std::slice::from_ref(single)
        } else {
            &self.quote_assets
        }
    }

    #[doc = "Returns the declared quote asset matching `amount`, if any."]
    #[must_use]
    pub fn quote_asset_for(&self, amount: &CustomAmountMapping) -> Option<&CustomQuoteAsset> {
        if !quote(amount.unit) {
            return None;
        }
        if let Some(code) = amount.asset.as_deref() {
            self.declared_quote_assets()
                .iter()
                .find(|asset| asset.code == code)
        } else {
            self.quote_asset.as_ref()
        }
    }

    #[doc = "Whether the book's scale preserves the single declared quote asset's units."]
    #[must_use]
    pub fn accepts_quote_precision(&self, precision: u8) -> bool {
        self.quote_asset
            .as_ref()
            .is_some_and(|quote| self.accepts_quote_asset_precision(&quote.code, precision))
    }

    #[doc = "Whether the book's scale preserves the named quote asset's units. Decimal quotes accept any catalogue precision up to the ledger maximum when amounts fit; minor-unit quotes require the exact declared precision."]
    #[must_use]
    pub fn accepts_quote_asset_precision(&self, code: &str, precision: u8) -> bool {
        let Some(quote) = self
            .declared_quote_assets()
            .iter()
            .find(|asset| asset.code == code)
        else {
            return false;
        };
        if precision > MAX_PRECISION {
            return false;
        }
        precision == quote.precision || !validate::uses_quote_minor(self, code)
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
                if let CustomAmountSelector::Column(value)
                | CustomAmountSelector::ColumnOrZero(value) = &mapping.selector
                {
                    columns.insert(&value.column);
                }
            }
            if let CustomEventMapping::ManagedDeposit {
                txid: Some(value), ..
            }
            | CustomEventMapping::ManagedWithdrawal {
                txid: Some(value), ..
            } = &pattern.event
            {
                columns.insert(&value.column);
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

pub(super) fn name(value: &str) -> Result<(), CustomMappingError> {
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
            .any(|amount| amount.sign == CustomAmountSign::Signed)
    {
        return Err(invalid("signed amount requires a paired trade"));
    }
    match value {
        CustomEventMapping::Ignore => {}
        CustomEventMapping::ManagedMovement {
            movement,
            amount,
            fee,
        } => managed_movement(*movement, amount, fee.as_ref())?,
        CustomEventMapping::PairedTradeLeg { amount, fee } => {
            if amount.sign != CustomAmountSign::Signed || !same_asset(amount, fee) {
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
            txid,
        }
        | CustomEventMapping::ManagedWithdrawal {
            principal_excluding_fee: gross_principal,
            fee,
            txid,
        } => {
            principal(gross_principal)?;
            fee_mapping(fee)?;
            if let Some(txid) = txid {
                selector(txid)?;
            }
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
            if btc(gross_sold.unit) == btc(gross_bought.unit) {
                return Err(invalid("managed trade units"));
            }
        }
    }
    Ok(())
}

fn managed_movement(
    movement: CustomMovementKind,
    amount: &CustomAmountMapping,
    fee: Option<&CustomAmountMapping>,
) -> Result<(), CustomMappingError> {
    principal(amount)?;
    if movement.is_bitcoin() != btc(amount.unit) {
        return Err(invalid("managed movement units"));
    }
    if let Some(fee) = fee {
        if movement.is_bitcoin() || !same_asset(amount, fee) {
            return Err(invalid(
                "managed movement fee requires a fiat movement and the amount's asset",
            ));
        }
        fee_mapping(fee)?;
    }
    Ok(())
}

fn principal(value: &CustomAmountMapping) -> Result<(), CustomMappingError> {
    match &value.selector {
        CustomAmountSelector::Column(selector_value) => selector(selector_value),
        CustomAmountSelector::ColumnOrZero(_) | CustomAmountSelector::LiteralZero => {
            Err(invalid("principal literal"))
        }
    }
}

fn fee_mapping(value: &CustomAmountMapping) -> Result<(), CustomMappingError> {
    if value.sign == CustomAmountSign::Signed {
        return Err(invalid(
            "signed fees require an explicit charge or rebate rule",
        ));
    }
    match &value.selector {
        CustomAmountSelector::Column(selector_value)
        | CustomAmountSelector::ColumnOrZero(selector_value) => selector(selector_value),
        CustomAmountSelector::LiteralZero if value.sign == CustomAmountSign::Unsigned => Ok(()),
        CustomAmountSelector::LiteralZero => Err(invalid("literal zero sign")),
    }
}

pub(super) fn amounts(value: &CustomEventMapping) -> Vec<&CustomAmountMapping> {
    match value {
        CustomEventMapping::Ignore => Vec::new(),
        CustomEventMapping::ManagedMovement { amount, fee, .. } => {
            std::iter::once(amount).chain(fee).collect()
        }
        CustomEventMapping::PairedTradeLeg { amount, fee } => vec![amount, fee],
        CustomEventMapping::ManagedDeposit {
            gross_principal,
            fee,
            ..
        }
        | CustomEventMapping::ManagedWithdrawal {
            principal_excluding_fee: gross_principal,
            fee,
            ..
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

pub(super) const fn quote(unit: CustomAmountUnit) -> bool {
    matches!(unit, CustomAmountUnit::Quote | CustomAmountUnit::QuoteMinor)
}

fn same_asset(left: &CustomAmountMapping, right: &CustomAmountMapping) -> bool {
    btc(left.unit) == btc(right.unit) && left.asset == right.asset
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

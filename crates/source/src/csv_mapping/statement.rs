#![doc = "Dispatches local CSV mapping documents to their typed statement decoders."]

use super::{CsvMapping, layout};
use crate::custom::{CustomCsvMapping, CustomMappingError};
use serde_json::Value;

#[doc = "Typed statement interpreter selected by a local mapping document."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatementMapping {
    #[doc = "Managed BTC transfers or BTC/fiat trades with explicit event rules."]
    Custom(CustomCsvMapping),
    #[doc = "Phoenix or Phoenixd wallet-payment history."]
    Phoenix(CsvMapping),
    #[doc = "River account activity or realized BTC sales."]
    River(CsvMapping),
    #[doc = "Lightning payment observations."]
    Lightning(CsvMapping),
    #[doc = "On-chain Bitcoin movements."]
    Onchain(CsvMapping),
    #[doc = "On-chain Liquid transactions and their wallet evidence."]
    Liquid(CsvMapping),
}

impl StatementMapping {
    #[doc = "The statement family's `format` name; an exchange mapping may also omit it."]
    #[must_use]
    pub const fn format(&self) -> &'static str {
        match self {
            Self::Custom(_) => "exchange",
            Self::Phoenix(_) => "phoenix",
            Self::River(_) => "river",
            Self::Lightning(_) => "lightning",
            Self::Onchain(_) => "onchain",
            Self::Liquid(_) => "liquid",
        }
    }
}

#[doc = "Decodes a bounded mapping document and checks its declared statement family."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Rejects unexpected fields or selectors, unknown families and invalid mapping bounds."]
pub fn decode_statement_mapping(bytes: &[u8]) -> Result<StatementMapping, CustomMappingError> {
    let mut value = layout::mapping_json(bytes)?;
    let Value::Object(fields) = &mut value else {
        return Err(CustomMappingError::Invalid(
            "mapping JSON must be an object",
        ));
    };
    super::version::check_json_version(fields)?;
    let format = fields.remove("format");
    match format.as_ref() {
        None => decode_managed(value),
        Some(Value::String(format)) => match format.as_str() {
            "custom" | "exchange" => decode_managed(value),
            "phoenix" => decode_layouts(value, StatementMapping::Phoenix),
            "river" => decode_layouts(value, StatementMapping::River),
            "lightning" => decode_layouts(value, StatementMapping::Lightning),
            "onchain" => decode_layouts(value, StatementMapping::Onchain),
            "liquid" => decode_layouts(value, StatementMapping::Liquid),
            _ => Err(CustomMappingError::Invalid("CSV mapping format")),
        },
        Some(_) => Err(CustomMappingError::Invalid("CSV mapping format")),
    }
}

fn decode_managed(value: Value) -> Result<StatementMapping, CustomMappingError> {
    let mapping: CustomCsvMapping =
        serde_json::from_value(value).map_err(|error| layout::json_fault(&error))?;
    mapping.validate()?;
    Ok(StatementMapping::Custom(mapping))
}

fn decode_layouts(
    value: Value,
    interpret: fn(CsvMapping) -> StatementMapping,
) -> Result<StatementMapping, CustomMappingError> {
    let mapping: CsvMapping =
        serde_json::from_value(value).map_err(|error| layout::json_fault(&error))?;
    mapping.validate()?;
    Ok(interpret(mapping))
}

#![doc = r" Custom connection settings: the statement mapping every import of the connection reads."]

use super::{ConfigurationReason, Deserialize, FieldProblem, Serialize, fmt};
use clams_source::custom::MAX_CUSTOM_MAPPING_BYTES;

#[doc = r" The statement mapping saved with a Custom connection, so every import of its exports reads"]
#[doc = r" the same columns, units and source identities. The application validates its contents."]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CustomConnectionConfiguration {
    #[doc = r" The mapping JSON document, saved as supplied."]
    pub mapping: String,
}

impl CustomConnectionConfiguration {
    #[doc = r" Checks that the mapping is present and within the mapping byte bound."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the broken field."]
    pub fn check(&self) -> Result<(), ConfigurationReason> {
        if self.mapping.is_empty() || self.mapping.len() > MAX_CUSTOM_MAPPING_BYTES {
            return Err(ConfigurationReason::field(
                "mapping",
                FieldProblem::Text {
                    max_bytes: MAX_CUSTOM_MAPPING_BYTES,
                },
            ));
        }
        Ok(())
    }
}

impl fmt::Debug for CustomConnectionConfiguration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "CustomConnectionConfiguration(mapping: {} bytes)",
            self.mapping.len()
        )
    }
}

#![doc = "Validated accounting quantity units, independent of currencies and source networks."]

use std::{fmt, str::FromStr};

use super::{Deserialize, Serialize, StorageError, text};

#[doc = "An explicit accounting unit such as sat, USD, share, gram or troy-ounce."]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct AssetUnit(String);

impl AssetUnit {
    #[doc = "Returns the exact unit label; no conversion or rounding is implied."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for AssetUnit {
    type Err = StorageError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        text("asset unit", value, 128)?;
        Ok(Self(value.to_owned()))
    }
}

impl TryFrom<String> for AssetUnit {
    type Error = StorageError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<AssetUnit> for String {
    fn from(value: AssetUnit) -> Self {
        value.0
    }
}

impl fmt::Display for AssetUnit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

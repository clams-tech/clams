#![doc = "Exact amount wrapper for source records."]
use super::{Amount, Deref, Deserialize, Deserializer, Serialize, Serializer, de};

#[doc = r" An exact [`Amount`] with a portable serde representation."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExactAmount(Amount);

impl ExactAmount {
    #[doc = r" Wraps a validated ledger amount."]
    #[must_use]
    pub const fn new(amount: Amount) -> Self {
        Self(amount)
    }

    #[doc = r" Returns the validated ledger amount."]
    #[must_use]
    pub const fn into_amount(self) -> Amount {
        self.0
    }
}

impl Deref for ExactAmount {
    type Target = Amount;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl From<Amount> for ExactAmount {
    fn from(value: Amount) -> Self {
        Self(value)
    }
}

impl Serialize for ExactAmount {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        #[derive(Serialize)]
        struct Repr<'a> {
            value: &'a str,
            precision: u8,
        }

        let value = self.0.to_string();
        Repr {
            value: &value,
            precision: self.0.precision(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ExactAmount {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Repr {
            value: String,
            precision: u8,
        }

        let repr = Repr::deserialize(deserializer)?;
        Amount::parse(&repr.value, repr.precision)
            .map(Self)
            .map_err(de::Error::custom)
    }
}

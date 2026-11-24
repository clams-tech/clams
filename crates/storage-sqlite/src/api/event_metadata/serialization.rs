#![doc = r" Serde representations of journal, line and account identities in event metadata."]

pub(super) mod journal_id_serde {
    use clams_ledger::JournalId;
    use serde::{Deserialize as _, Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(
        value: &JournalId,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(value.as_str())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<JournalId, D::Error> {
        JournalId::new(&String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

pub(super) mod line_id_serde {
    use clams_ledger::LineId;
    use serde::{Deserialize as _, Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(
        value: &LineId,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(value.as_str())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<LineId, D::Error> {
        LineId::new(&String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

pub(super) mod account_id_serde {
    use std::str::FromStr as _;

    use clams_ledger::AccountId;
    use serde::{Deserialize as _, Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(
        value: &AccountId,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<AccountId, D::Error> {
        AccountId::from_str(&String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

pub(super) mod datetime_serde {
    use clams_ledger::{DateTime, Utc};
    use serde::{Deserialize as _, Deserializer, Serialize as _, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(
        value: &DateTime<Utc>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        (value.timestamp(), value.timestamp_subsec_nanos()).serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<DateTime<Utc>, D::Error> {
        let (seconds, nanos) = <(i64, u32)>::deserialize(deserializer)?;
        DateTime::from_timestamp(seconds, nanos)
            .ok_or_else(|| de::Error::custom("invalid event metadata timestamp"))
    }
}

pub(super) mod decimal_serde {
    use clams_ledger::Decimal;
    use serde::{Deserialize as _, Deserializer, Serialize as _, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(
        value: &Decimal,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        (value.mantissa().to_string(), value.scale()).serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Decimal, D::Error> {
        let (mantissa, scale) = <(String, u32)>::deserialize(deserializer)?;
        let mantissa = mantissa.parse::<i128>().map_err(de::Error::custom)?;
        Decimal::try_from_i128_with_scale(mantissa, scale).map_err(de::Error::custom)
    }
}

pub(super) mod optional_decimal_serde {
    use std::borrow::Borrow;

    use clams_ledger::Decimal;
    use serde::{Deserialize as _, Deserializer, Serialize as _, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(
        value: impl Borrow<Option<Decimal>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value
            .borrow()
            .map(|decimal| (decimal.mantissa().to_string(), decimal.scale()))
            .serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Decimal>, D::Error> {
        let Some((mantissa, scale)) = Option::<(String, u32)>::deserialize(deserializer)? else {
            return Ok(None);
        };
        let mantissa = mantissa.parse::<i128>().map_err(de::Error::custom)?;
        Decimal::try_from_i128_with_scale(mantissa, scale)
            .map(Some)
            .map_err(de::Error::custom)
    }
}

pub(super) fn journal_ids<S: serde::Serializer>(
    ids: &[clams_ledger::JournalId],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(ids.iter().map(clams_ledger::JournalId::as_str))
}

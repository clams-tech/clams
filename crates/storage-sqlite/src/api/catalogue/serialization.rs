#![doc = r" Serde representations of catalogue identities and explicitly present optional fields."]

use serde::Deserialize;

pub(super) fn required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}

pub(super) mod account_id {
    use clams_ledger::AccountId;
    use serde::{Deserialize, Deserializer, Serializer};
    pub(crate) fn serialize<S: Serializer>(
        id: &AccountId,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&id.to_string())
    }
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<AccountId, D::Error> {
        let text = String::deserialize(deserializer)?;

        text.parse::<AccountId>().map_err(serde::de::Error::custom)
    }
}

pub(super) mod asset_id {
    use clams_ledger::AssetId;
    use serde::{Deserialize, Deserializer, Serializer};
    pub(crate) fn serialize<S: Serializer>(id: &AssetId, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&id.to_string())
    }
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<AssetId, D::Error> {
        let text = String::deserialize(deserializer)?;

        text.parse::<AssetId>().map_err(serde::de::Error::custom)
    }
}

pub(crate) mod onchain_source_id {
    use clams_ledger::OnchainSourceId;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::ops::Deref;
    pub(crate) fn serialize<S: Serializer>(
        id: &OnchainSourceId,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&id.to_string())
    }
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<OnchainSourceId, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse::<OnchainSourceId>()
            .map_err(serde::de::Error::custom)
    }

    pub(crate) fn serialize_optional<S, O>(id: O, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        O: Deref<Target = Option<OnchainSourceId>>,
    {
        id.deref()
            .as_ref()
            .map(ToString::to_string)
            .serialize(serializer)
    }

    pub(crate) fn deserialize_optional<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<OnchainSourceId>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|text| {
                text.parse::<OnchainSourceId>()
                    .map_err(serde::de::Error::custom)
            })
            .transpose()
    }
}

pub(crate) mod connection_id {
    use clams_ledger::ConnectionId;
    use serde::{Deserialize, Deserializer, Serializer};
    pub(crate) fn serialize<S: Serializer>(
        id: &ConnectionId,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&id.to_string())
    }
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ConnectionId, D::Error> {
        let text = String::deserialize(deserializer)?;

        text.parse::<ConnectionId>()
            .map_err(serde::de::Error::custom)
    }
}

pub(crate) mod connection_ids {
    use clams_ledger::ConnectionId;
    use serde::{Deserialize, Deserializer, Serializer, ser::SerializeSeq as _};
    pub(crate) fn serialize<S: Serializer>(
        ids: &[ConnectionId],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(ids.len()))?;
        for id in ids {
            sequence.serialize_element(&id.to_string())?;
        }
        sequence.end()
    }
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<ConnectionId>, D::Error> {
        Vec::<String>::deserialize(deserializer)?
            .iter()
            .map(|text| {
                text.parse::<ConnectionId>()
                    .map_err(serde::de::Error::custom)
            })
            .collect()
    }
}

pub(super) mod optional_account_id {
    use clams_ledger::AccountId;
    use serde::{Deserialize, Deserializer};
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<AccountId>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|text| text.parse::<AccountId>().map_err(serde::de::Error::custom))
            .transpose()
    }
}

#![doc = r" Serde representations of UUID and connection identities."]

use super::{ConnectionId, Deserialize, Deserializer, Serializer, Uuid, de};

pub(super) mod optional_asset_id {
    use super::{Deserialize, Deserializer, Serializer, de};
    use clams_ledger::AssetId;

    pub(crate) fn serialize<S: Serializer>(
        value: impl std::ops::Deref<Target = Option<AssetId>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value.as_ref() {
            Some(id) => serializer.serialize_some(&id.to_string()),
            None => serializer.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<AssetId>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|value| value.parse().map_err(de::Error::custom))
            .transpose()
    }
}

pub(crate) mod uuid_serde {
    use super::{Deserialize, Deserializer, Serializer, Uuid, de};

    pub(crate) fn serialize<S>(value: &Uuid, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&value.to_string())
    }

    pub(crate) fn deserialize<'de, D>(deserializer: D) -> Result<Uuid, D::Error>
    where
        D: Deserializer<'de>,
    {
        Uuid::parse_str(&String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

pub(super) mod connection_id_serde {
    use super::{ConnectionId, Deserialize, Deserializer, Serializer, de};

    pub(crate) fn serialize<S>(value: &ConnectionId, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&value.to_string())
    }

    pub(crate) fn deserialize<'de, D>(deserializer: D) -> Result<ConnectionId, D::Error>
    where
        D: Deserializer<'de>,
    {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}

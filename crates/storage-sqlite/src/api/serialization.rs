#![doc = r" Serde representations of connection identities."]

use super::{ConnectionId, Deserialize, Deserializer, Serializer, de};

pub(crate) mod connection_id_serde {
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

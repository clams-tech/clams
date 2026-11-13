#![doc = "Canonical text codecs for ledger connection identifiers."]

use clams_ledger::ConnectionId;
use serde::{Serialize, Serializer};

pub(crate) trait Textual {
    type Text: Serialize;

    fn text(&self) -> Self::Text;
}

impl Textual for ConnectionId {
    type Text = String;

    fn text(&self) -> String {
        self.to_string()
    }
}

impl Textual for Option<ConnectionId> {
    type Text = Option<String>;

    fn text(&self) -> Option<String> {
        self.as_ref().map(ToString::to_string)
    }
}

impl Textual for Vec<ConnectionId> {
    type Text = Vec<String>;

    fn text(&self) -> Vec<String> {
        self.iter().map(ToString::to_string).collect()
    }
}

pub(crate) fn text<T: Textual, S: Serializer>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
    value.text().serialize(serializer)
}

pub(crate) fn connection_ids<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<ConnectionId>, D::Error> {
    use serde::{Deserialize as _, de::Error as _};
    Vec::<String>::deserialize(deserializer)?
        .into_iter()
        .map(|value| value.parse().map_err(D::Error::custom))
        .collect()
}

pub(crate) fn connection_id<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<ConnectionId, D::Error> {
    use serde::{Deserialize as _, de::Error as _};
    String::deserialize(deserializer)?
        .parse()
        .map_err(D::Error::custom)
}

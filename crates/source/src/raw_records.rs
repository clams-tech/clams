#![doc = "Bounded raw record arrays borrowed from JSON responses."]
use crate::{Cause, native_json::Unique};
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;
use std::{collections::BTreeSet, fmt};

#[doc = r" Raw JSON records read from a bounded array, with an overflow flag."]
pub(crate) struct RawRecords<'a> {
    pub records: Vec<&'a RawValue>,
    pub too_large: bool,
}

#[doc = r" Reads a JSON array of at most `limit` raw records; further elements only set `too_large`."]
pub(crate) struct BoundedRecords {
    pub limit: usize,
    pub expecting: &'static str,
}

impl<'de> DeserializeSeed<'de> for BoundedRecords {
    type Value = RawRecords<'de>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for BoundedRecords {
    type Value = RawRecords<'de>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.expecting)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut records = Vec::with_capacity(self.limit);
        while records.len() < self.limit {
            match seq.next_element::<&'de RawValue>()? {
                Some(raw) => records.push(raw),
                None => {
                    return Ok(RawRecords {
                        records,
                        too_large: false,
                    });
                }
            }
        }
        let mut too_large = false;
        while seq.next_element::<IgnoredAny>()?.is_some() {
            too_large = true;
        }
        Ok(RawRecords { records, too_large })
    }
}

#[doc = r" Receives the fields of one JSON object whose keys are unique."]
pub(crate) trait ObjectFields<'de>: Sized {
    type Output;

    #[doc = r" Consumes the value of `key`; unknown keys must still be consumed."]
    fn field<A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error>;

    #[doc = r" Completes the object, or names the missing field."]
    fn finish(self) -> Result<Self::Output, &'static str>;
}

#[doc = r" Consumes one value of any shape after checking nested objects for duplicate keys."]
pub(crate) fn skip_value<'de, A: MapAccess<'de>>(map: &mut A) -> Result<(), A::Error> {
    map.next_value::<Unique>().map(drop)
}

#[doc = r" Reads a JSON object with unique keys and hands each field to `fields`."]
pub(crate) struct UniqueObject<F> {
    pub fields: F,
    pub expecting: &'static str,
}

impl<'de, F: ObjectFields<'de>> DeserializeSeed<'de> for UniqueObject<F> {
    type Value = F::Output;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de, F: ObjectFields<'de>> Visitor<'de> for UniqueObject<F> {
    type Value = F::Output;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.expecting)
    }

    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut seen = BTreeSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !seen.insert(key.clone()) {
                return Err(serde::de::Error::custom("duplicate key"));
            }
            self.fields.field(&key, &mut map)?;
        }
        self.fields.finish().map_err(serde::de::Error::custom)
    }
}

#[doc = r" Reads one bounded record array member into `slot`."]
pub(crate) fn records_member<'de, A: MapAccess<'de>>(
    map: &mut A,
    slot: &mut Option<RawRecords<'de>>,
    limit: usize,
    expecting: &'static str,
) -> Result<(), A::Error> {
    *slot = Some(map.next_value_seed(BoundedRecords { limit, expecting })?);
    Ok(())
}

#[doc = r" Fields of an object whose only meaningful member is one bounded record array."]
pub(crate) struct RecordsField<'de> {
    field: &'static str,
    limit: usize,
    records: Option<RawRecords<'de>>,
}

impl<'de> ObjectFields<'de> for RecordsField<'de> {
    type Output = RawRecords<'de>;

    fn field<A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error> {
        if key == self.field {
            records_member(map, &mut self.records, self.limit, "a bounded record array")
        } else {
            skip_value(map)
        }
    }

    fn finish(self) -> Result<Self::Output, &'static str> {
        self.records.ok_or("missing record array")
    }
}

#[doc = r" Reads a JSON object with unique keys whose `field` is a bounded array of raw records."]
pub(crate) const fn records_object<'de>(
    field: &'static str,
    limit: usize,
    expecting: &'static str,
) -> UniqueObject<RecordsField<'de>> {
    UniqueObject {
        fields: RecordsField {
            field,
            limit,
            records: None,
        },
        expecting,
    }
}

#[doc = r" Deserializes one complete JSON document with `seed`, rejecting trailing data."]
pub(crate) fn from_exact<'de, S: DeserializeSeed<'de>>(
    bytes: &'de [u8],
    seed: S,
) -> Result<S::Value, Cause> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let value = seed.deserialize(&mut deserializer)?;
    deserializer.end()?;
    Ok(value)
}

#[doc = r" Reads a bounded array of raw records from either a top-level JSON array or an object whose `field` holds that array."]
pub(crate) fn array_or_records_object<'de>(
    bytes: &'de [u8],
    field: &'static str,
    limit: usize,
    expecting: &'static str,
) -> Result<RawRecords<'de>, Cause> {
    let first = bytes.iter().find(|byte| !byte.is_ascii_whitespace());
    if first == Some(&b'[') {
        from_exact(bytes, BoundedRecords { limit, expecting })
    } else {
        from_exact(bytes, records_object(field, limit, expecting))
    }
}

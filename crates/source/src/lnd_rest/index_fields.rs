#![doc = "Index fields of indexed LND history pages."]
use crate::native_json::NativeU64;
use crate::raw_records::{ObjectFields, RawRecords, records_member, skip_value};
use serde::de::MapAccess;
use serde_json::value::RawValue;

#[doc = r" Raw records of one LND index-paged response with the reported index bounds."]
pub(super) struct IndexedRecords<'a> {
    pub records: Vec<&'a RawValue>,
    pub first: Option<u64>,
    pub last: Option<u64>,
    pub too_large: bool,
}

#[doc = r" Names the members of an LND index-paged response."]
pub(super) struct IndexKeys {
    pub records: &'static str,
    pub records_expecting: &'static str,
    pub first: &'static str,
    pub last: &'static str,
}

#[doc = r" Reads one bounded record array and its canonical decimal first/last index members."]
pub(super) struct IndexFields<'de> {
    keys: IndexKeys,
    limit: usize,
    records: Option<RawRecords<'de>>,
    first: Option<u64>,
    last: Option<u64>,
}

impl IndexFields<'_> {
    pub(super) const fn new(keys: IndexKeys, limit: usize) -> Self {
        Self {
            keys,
            limit,
            records: None,
            first: None,
            last: None,
        }
    }
}

impl<'de> ObjectFields<'de> for IndexFields<'de> {
    type Output = IndexedRecords<'de>;

    fn field<A: MapAccess<'de>>(&mut self, key: &str, map: &mut A) -> Result<(), A::Error> {
        if key == self.keys.records {
            records_member(
                map,
                &mut self.records,
                self.limit,
                self.keys.records_expecting,
            )
        } else if key == self.keys.first {
            self.first = Some(map.next_value::<NativeU64>()?.0);
            Ok(())
        } else if key == self.keys.last {
            self.last = Some(map.next_value::<NativeU64>()?.0);
            Ok(())
        } else {
            skip_value(map)
        }
    }

    fn finish(self) -> Result<Self::Output, &'static str> {
        let page = self.records.ok_or("missing page records")?;
        Ok(IndexedRecords {
            records: page.records,
            first: self.first,
            last: self.last,
            too_large: page.too_large,
        })
    }
}

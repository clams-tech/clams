#![doc = "Offset-paginated LND pages."]
use super::{DecodeError, page};
use std::{fmt, marker::PhantomData};

#[doc = r" A structurally checked page in one of LND's native index domains."]
#[derive(Clone, PartialEq, Eq)]
pub struct OffsetPage<Record> {
    records: Vec<Record>,
    next_offset: u64,
}

impl<Record> OffsetPage<Record> {
    #[doc = r" Exact source object slices in strictly increasing native-index order."]
    #[must_use]
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    #[doc = r" Exclusive native offset for the next request."]
    #[must_use]
    pub const fn next_offset(&self) -> u64 {
        self.next_offset
    }

    #[doc = r" Whether this empty response seals the current enumeration."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

impl<Record> fmt::Debug for OffsetPage<Record> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OffsetPage([redacted])")
    }
}

#[doc = r" One exact original object and its positive source-native index within dataset `Kind`."]
#[derive(Clone, PartialEq, Eq)]
pub struct OffsetRecord<'a, Kind> {
    original: &'a [u8],
    index: u64,
    kind: PhantomData<Kind>,
}

impl<'a, Kind> OffsetRecord<'a, Kind> {
    #[doc = r" Borrows the exact object bytes, preserving whitespace and JSON spelling."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }

    pub(super) const fn index(&self) -> u64 {
        self.index
    }
}

impl<Kind> fmt::Debug for OffsetRecord<'_, Kind> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OffsetRecord([redacted])")
    }
}

#[doc = r" Decodes one index-paged response of dataset `Kind`."]
pub(super) fn decode_offset_page<Kind>(
    bytes: &[u8],
    offset: u64,
    limit: u16,
    spec: page::PageSpec,
) -> Result<OffsetPage<OffsetRecord<'_, Kind>>, DecodeError> {
    let decoded = page::decode(bytes, offset, limit, spec)?;
    Ok(OffsetPage {
        records: decoded
            .records
            .into_iter()
            .map(|record| OffsetRecord {
                original: record.original,
                index: record.index,
                kind: PhantomData,
            })
            .collect(),
        next_offset: decoded.next_offset,
    })
}

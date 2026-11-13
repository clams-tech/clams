#![doc = r" Encoded-size accounting and unique-collection checks for storage values."]

use super::{BTreeSet, MAX_DURABLE_COUNTER, Serialize, StorageError, Write, io};

pub(crate) fn checked_size_u64(value: usize, resource: &'static str) -> Result<u64, StorageError> {
    u64::try_from(value).map_err(|source| {
        StorageError::InvalidInput(format!(
            "{resource} exceeds the u64 storage range: {source}"
        ))
    })
}

pub(super) fn encoded_len(value: &impl Serialize) -> Result<u64, StorageError> {
    let mut counter = ByteCounter::default();
    serde_json::to_writer(&mut counter, value)
        .map_err(|error| StorageError::InvalidInput(format!("DTO encoding failed: {error}")))?;
    Ok(counter.bytes)
}

#[derive(Default)]
struct ByteCounter {
    bytes: u64,
}

impl Write for ByteCounter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let length = u64::try_from(bytes.len()).map_err(io::Error::other)?;
        self.bytes = self
            .bytes
            .checked_add(length)
            .ok_or_else(|| io::Error::other("encoded DTO length does not fit u64"))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn collect_unique<T: Ord>(
    values: impl IntoIterator<Item = T>,
    resource: &'static str,
) -> Result<BTreeSet<T>, StorageError> {
    let mut unique = BTreeSet::new();
    for value in values {
        if !unique.insert(value) {
            return Err(StorageError::InvalidInput(format!(
                "duplicate {resource} in one operation"
            )));
        }
    }
    Ok(unique)
}

pub(super) const fn validate_counter(
    value: u64,
    resource: &'static str,
) -> Result<(), StorageError> {
    if value <= MAX_DURABLE_COUNTER {
        Ok(())
    } else {
        Err(StorageError::LimitExceeded {
            resource,
            maximum: MAX_DURABLE_COUNTER,
            actual: value,
        })
    }
}

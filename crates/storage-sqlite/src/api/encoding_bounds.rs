#![doc = r" Byte-bounded serialization checks for values that arrive from outside the process."]

use crate::api::StorageError;
use serde::Serialize;

#[doc = r" Validates a bounded serialized value without allocating its encoding."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns invalid input when the byte budget is exceeded or the value cannot be encoded."]
pub fn bounded<T: Serialize + ?Sized>(value: &T, limit: usize) -> Result<(), StorageError> {
    bounded_encoded_size(value, limit)
        .map(|_| ())
        .map_err(StorageError::invalid_because(
            "encoded value exceeds its byte bound",
        ))
}

#[doc = r" Counts a serialized value without allocating its encoding and enforces `limit`."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns a limit error when the encoding exceeds `limit`, and invalid input when it cannot be encoded."]
fn bounded_encoded_size<T: Serialize + ?Sized>(
    value: &T,
    limit: usize,
) -> Result<usize, StorageError> {
    struct Counter(usize, usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            if self.0 > self.1 {
                return Err(std::io::Error::other("encoded byte limit"));
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0, limit);
    let encoded = serde_json::to_writer(&mut counter, value);
    if counter.0 > limit {
        return Err(StorageError::LimitExceeded {
            resource: "encoded bytes",
            maximum: u64::try_from(limit).unwrap_or(u64::MAX),
            actual: u64::try_from(counter.0).unwrap_or(u64::MAX),
        });
    }
    encoded.map_err(StorageError::invalid_because("value cannot be encoded"))?;
    Ok(counter.0)
}

#![doc = r" Size-bounded JSON serialization."]

use std::io;

use serde::Serialize;

use super::{StorageError, checked_size_u64};

pub(crate) struct JsonBound {
    pub maximum: usize,
    pub resource: &'static str,
    pub maximum_label: &'static str,
    pub actual_label: &'static str,
    pub operation: &'static str,
}

struct Counter {
    bytes: usize,
    maximum: usize,
}

impl io::Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes = self.bytes.saturating_add(bytes.len());
        if self.bytes > self.maximum {
            return Err(io::Error::other("encoding exceeds byte bound"));
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn bounded_json(value: &impl Serialize, bound: &JsonBound) -> Result<(), StorageError> {
    let mut counter = Counter {
        bytes: 0,
        maximum: bound.maximum,
    };
    let result = serde_json::to_writer(&mut counter, value);
    if counter.bytes > bound.maximum {
        return Err(StorageError::LimitExceeded {
            resource: bound.resource,
            maximum: checked_size_u64(bound.maximum, bound.maximum_label)?,
            actual: checked_size_u64(counter.bytes, bound.actual_label)?,
        });
    }
    result.map_err(|error| StorageError::backend(bound.operation, error))
}

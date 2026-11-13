#![doc = r" Connection state codes."]

use crate::api::{ConnectionState, StorageError};

pub(crate) fn decode_connection_state(value: i64) -> Result<ConnectionState, StorageError> {
    match value {
        1 => Ok(ConnectionState::Active),
        2 => Ok(ConnectionState::Deleting),
        _ => Err(StorageError::Corruption(format!(
            "unknown connection state {value}"
        ))),
    }
}

pub(crate) const fn connection_state_code(value: ConnectionState) -> i64 {
    match value {
        ConnectionState::Active => 1,
        ConnectionState::Deleting => 2,
    }
}

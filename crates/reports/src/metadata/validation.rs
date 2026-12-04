#![doc = r" Report metadata text validation."]

use super::MAX_METADATA_TEXT_BYTES;
use clams_ledger::{AccountId, AssetId, ConnectionId};
use thiserror::Error;

#[doc = r" Metadata validation or collection construction failure."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MetadataError {
    #[doc = r" A metadata text field is empty."]
    #[error("{kind} {field} must not be empty")]
    EmptyText {
        #[doc = r" The kind of metadata being validated."]
        kind: &'static str,
        #[doc = r" The invalid metadata field."]
        field: &'static str,
    },
    #[doc = r" A metadata text field has leading or trailing whitespace."]
    #[error("{kind} {field} must not have leading or trailing whitespace")]
    UntrimmedText {
        #[doc = r" The kind of metadata being validated."]
        kind: &'static str,
        #[doc = r" The invalid metadata field."]
        field: &'static str,
    },
    #[doc = r" A metadata text field contains a Unicode control character."]
    #[error("{kind} {field} must not contain control characters")]
    ControlCharacter {
        #[doc = r" The kind of metadata being validated."]
        kind: &'static str,
        #[doc = r" The invalid metadata field."]
        field: &'static str,
    },
    #[doc = r" A metadata text field exceeds the UTF-8 byte limit."]
    #[error("{kind} {field} is {actual_bytes} bytes; maximum is {max_bytes} bytes")]
    TextTooLong {
        #[doc = r" The kind of metadata being validated."]
        kind: &'static str,
        #[doc = r" The invalid metadata field."]
        field: &'static str,
        #[doc = r" The supplied UTF-8 byte length."]
        actual_bytes: usize,
        #[doc = r" The allowed UTF-8 byte length."]
        max_bytes: usize,
    },
    #[doc = r" An asset precision exceeds the supported decimal precision."]
    #[error("asset {asset_id} precision {precision} exceeds the maximum precision {max_precision}")]
    AssetPrecisionTooHigh {
        #[doc = r" The asset whose precision is invalid."]
        asset_id: AssetId,
        #[doc = r" The supplied decimal precision."]
        precision: u8,
        #[doc = r" The maximum supported decimal precision."]
        max_precision: u8,
    },
    #[doc = r" The account collection contains the same identifier more than once."]
    #[error("duplicate account metadata for {account_id}")]
    DuplicateAccountId {
        #[doc = r" The duplicated account identifier."]
        account_id: AccountId,
    },
    #[doc = r" The asset collection contains the same identifier more than once."]
    #[error("duplicate asset metadata for {asset_id}")]
    DuplicateAssetId {
        #[doc = r" The duplicated asset identifier."]
        asset_id: AssetId,
    },
    #[doc = r" The connection collection contains the same identifier more than once."]
    #[error("duplicate connection metadata for {connection_id}")]
    DuplicateConnectionId {
        #[doc = r" The duplicated connection identifier."]
        connection_id: ConnectionId,
    },
}

pub(super) fn validate_text(
    value: &str,
    kind: &'static str,
    field: &'static str,
) -> Result<(), MetadataError> {
    if value.is_empty() {
        return Err(MetadataError::EmptyText { kind, field });
    }
    if value.len() > MAX_METADATA_TEXT_BYTES {
        return Err(MetadataError::TextTooLong {
            kind,
            field,
            actual_bytes: value.len(),
            max_bytes: MAX_METADATA_TEXT_BYTES,
        });
    }
    if value.trim() != value {
        return Err(MetadataError::UntrimmedText { kind, field });
    }
    if value.chars().any(char::is_control) {
        return Err(MetadataError::ControlCharacter { kind, field });
    }
    Ok(())
}

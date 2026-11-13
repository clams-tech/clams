#![doc = "LND on-chain transaction pages."]
use super::index_fields::{IndexFields, IndexKeys};
use super::{DecodeError, TransactionPageRequest, TransactionPaginationMode};
use crate::Cause;
use crate::raw_records::{UniqueObject, from_exact};
use crate::transactions::{NativeTransactionKind, NativeTransactionLimits, TransactionDecodeError};
use crate::{OriginalPayload, RecordEncoding};
use bitcoin::Txid;
use std::fmt;

#[doc = r" One structurally verified indexed or whole-response transaction result."]
#[derive(Clone, PartialEq, Eq)]
pub struct TransactionPage<'a> {
    indexes: Option<(u32, u32)>,
    records: Vec<TransactionPageRecord<'a>>,
}

impl<'a> TransactionPage<'a> {
    #[doc = r" Returned inclusive native index range, absent for a legacy whole response."]
    #[must_use]
    pub const fn indexes(&self) -> Option<(u32, u32)> {
        self.indexes
    }
    #[doc = r" Exact source rows in response order."]
    #[doc = r""]
    #[doc = r" Indexed LND responses preserve descending index order: the first row"]
    #[doc = r" corresponds to the returned `last_index`, and the final row corresponds"]
    #[doc = r" to `first_index`. Whole-response legacy pages have no native indexes."]
    #[must_use]
    pub fn records(&self) -> &[TransactionPageRecord<'a>] {
        &self.records
    }
    #[doc = r" Whether this response contains no transaction rows."]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

#[doc = r" Exact row bytes and consensus-proven native transaction hash."]
#[derive(Clone, PartialEq, Eq)]
pub struct TransactionPageRecord<'a> {
    original: &'a [u8],
    transaction_hash: Txid,
}

impl<'a> TransactionPageRecord<'a> {
    #[doc = r" Borrows the exact object bytes, preserving whitespace and field presence."]
    #[must_use]
    pub const fn original(&self) -> &'a [u8] {
        self.original
    }
    #[doc = r" Txid proven against the row's complete raw consensus transaction."]
    #[must_use]
    pub const fn transaction_hash(&self) -> Txid {
        self.transaction_hash
    }
}

pub(super) fn decode(
    bytes: &[u8],
    request: TransactionPageRequest,
) -> Result<TransactionPage<'_>, DecodeError> {
    let raw = from_exact(
        bytes,
        UniqueObject {
            fields: IndexFields::new(
                IndexKeys {
                    records: "transactions",
                    records_expecting: "bounded transaction rows",
                    first: "first_index",
                    last: "last_index",
                },
                usize::from(request.max_transactions()),
            ),
            expecting: "an LND GetTransactions response",
        },
    )
    .map_err(DecodeError::InvalidJson)?;
    if raw.too_large {
        return Err(DecodeError::PageTooLarge(Cause::Rejected));
    }
    let mut records = Vec::with_capacity(raw.records.len());
    for row in raw.records {
        let original = row.get().as_bytes();
        let payload = OriginalPayload::new(original.to_vec(), RecordEncoding::Json);
        let identity = crate::transactions::decode_native_transaction_identity(
            &payload,
            NativeTransactionKind::LndGetTransactions,
            NativeTransactionLimits {
                max_payload_bytes: super::MAX_RESPONSE_BYTES,
                max_transaction_bytes: super::MAX_RESPONSE_BYTES,
            },
        )
        .map_err(|error| match error {
            TransactionDecodeError::InvalidJson(cause) => DecodeError::InvalidJson(cause),
            TransactionDecodeError::InvalidProtobuf(cause)
            | TransactionDecodeError::InvalidTransaction(cause)
            | TransactionDecodeError::InvalidField(_, cause) => DecodeError::InvalidField(cause),
            TransactionDecodeError::PayloadTooLarge
            | TransactionDecodeError::TransactionTooLarge
            | TransactionDecodeError::UnsupportedEncoding
            | TransactionDecodeError::MissingField(_)
            | TransactionDecodeError::ConflictingField(_) => {
                DecodeError::InvalidField(Cause::Rejected)
            }
        })?;
        records.push(TransactionPageRecord {
            original,
            transaction_hash: identity.transaction().compute_txid(),
        });
    }
    validate_indexes(raw.first, raw.last, records, request)
}

fn validate_indexes(
    first: Option<u64>,
    last: Option<u64>,
    records: Vec<TransactionPageRecord<'_>>,
    request: TransactionPageRequest,
) -> Result<TransactionPage<'_>, DecodeError> {
    if request.mode() == TransactionPaginationMode::WholeResponse {
        if request.index_offset() != 0 || first.is_some() || last.is_some() {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        return Ok(TransactionPage {
            indexes: None,
            records,
        });
    }
    if records.is_empty() {
        if first.unwrap_or(0) != 0 || last.unwrap_or(0) != 0 {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        return Ok(TransactionPage {
            indexes: Some((0, 0)),
            records,
        });
    }
    let first = u32::try_from(first.ok_or(DecodeError::InvalidOrder(Cause::Rejected))?)
        .map_err(|error| DecodeError::InvalidOrder(Cause::from(error)))?;
    let last = u32::try_from(last.ok_or(DecodeError::InvalidOrder(Cause::Rejected))?)
        .map_err(|error| DecodeError::InvalidOrder(Cause::from(error)))?;
    let length = u32::try_from(records.len())
        .map_err(|error| DecodeError::InvalidOrder(Cause::from(error)))?;
    let expected_last = request
        .index_offset()
        .checked_add(length.saturating_sub(1))
        .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?;
    if first != request.index_offset() || last != expected_last {
        return Err(DecodeError::InvalidOrder(Cause::Rejected));
    }
    Ok(TransactionPage {
        indexes: Some((first, last)),
        records,
    })
}

impl fmt::Debug for TransactionPage<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TransactionPage([redacted])")
    }
}
impl fmt::Debug for TransactionPageRecord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TransactionPageRecord([redacted])")
    }
}

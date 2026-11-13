#![doc = r" `TransactionDetails` page decoding in LND's inclusive index domain."]

use super::model::{DecodeError, Limits, TransactionPage, TransactionRecord};
use super::scan::{ScanError, scan};
use crate::Cause;
use crate::lnd_rest::{TransactionPageRequest, TransactionPaginationMode};
use bitcoin::Txid;
use bitcoin::{consensus, hex::FromHex};
use lnd_rs::proto::lnrpc::Transaction;
use prost::Message;

#[doc = r" `TransactionDetails` non-repeated fields."]
const DETAILS_SCALARS: &[u32] = &[2, 3];
#[doc = r" `TransactionDetails.transactions` field number."]
const RECORD_FIELD: u32 = 1;
#[doc = r" `TransactionDetails.last_index` field number."]
const LAST_INDEX: u32 = 2;
#[doc = r" `TransactionDetails.first_index` field number."]
const FIRST_INDEX: u32 = 3;
#[doc = r" `lnrpc.Transaction` non-repeated fields (8, 11, and 12 are repeated)."]
pub(crate) const TRANSACTION_SCALARS: &[u32] = &[1, 2, 3, 4, 5, 6, 7, 9, 10];

#[doc = r" Decodes one `TransactionDetails` envelope and its exact nested rows."]
#[doc = r""]
#[doc = r" The row cap from the request bounds the retained row vector before any row"]
#[doc = r" is decoded. A nonempty page must agree with the request's inclusive"]
#[doc = r" position domain: the first returned index is the request offset and the"]
#[doc = r" last is the offset plus the row count minus one, all without overflow. An"]
#[doc = r" empty page requires absent (proto3 zero) first/last indexes. Each row is"]
#[doc = r" validated by the generated lnrpc decoder and its consensus-proven identity;"]
#[doc = r" no ownership, purpose, or confirmation inference is made."]
pub(super) fn transaction_page(
    bytes: &[u8],
    request: TransactionPageRequest,
    limits: Limits,
) -> Result<TransactionPage<'_>, DecodeError> {
    let limit = usize::from(request.max_transactions());
    let mut rows: Vec<&[u8]> = Vec::with_capacity(limit.min(1000));
    let (mut first, mut last) = (None, None);
    scan::<_, DecodeError>(bytes, DETAILS_SCALARS, |number, value| {
        match number {
            RECORD_FIELD => {
                let row = value
                    .as_bytes()
                    .ok_or(ScanError::InvalidWire(Cause::Rejected))?;
                if rows.len() >= limit {
                    return Err(DecodeError::PageTooLarge);
                }
                rows.push(row);
            }
            LAST_INDEX => {
                last = Some(
                    value
                        .as_varint()
                        .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
                );
            }
            FIRST_INDEX => {
                first = Some(
                    value
                        .as_varint()
                        .ok_or(ScanError::InvalidWire(Cause::Rejected))?,
                );
            }
            _ => {}
        }
        Ok(())
    })?;
    let indexes = page_indexes(request, rows.len(), first, last)?;
    let rows = rows
        .into_iter()
        .map(|row| decode_row(row, limits.max_payload_bytes))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(TransactionPage { indexes, rows })
}

#[doc = r" Checks returned first/last indexes against the request's position domain."]
fn page_indexes(
    request: TransactionPageRequest,
    row_count: usize,
    first: Option<u64>,
    last: Option<u64>,
) -> Result<Option<(u64, u64)>, DecodeError> {
    if request.mode() == TransactionPaginationMode::WholeResponse {
        if request.index_offset() != 0 || first.is_some() || last.is_some() {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        return Ok(None);
    }
    if row_count == 0 {
        if first.unwrap_or(0) != 0 || last.unwrap_or(0) != 0 {
            return Err(DecodeError::InvalidOrder(Cause::Rejected));
        }
        return Ok(Some((0, 0)));
    }
    let expected_first = u64::from(request.index_offset());
    let expected_last = request
        .index_offset()
        .checked_add(
            u32::try_from(row_count.saturating_sub(1))
                .map_err(|error| DecodeError::InvalidOrder(Cause::from(error)))?,
        )
        .ok_or(DecodeError::InvalidOrder(Cause::Rejected))?;
    if first.unwrap_or(0) != expected_first || last.unwrap_or(0) != u64::from(expected_last) {
        return Err(DecodeError::InvalidOrder(Cause::Rejected));
    }
    Ok(Some((expected_first, u64::from(expected_last))))
}

#[doc = r" Decodes one exact nested transaction row and takes its reported hash as"]
#[doc = r" the identity of its raw consensus bytes."]
fn decode_row(
    row: &[u8],
    max_transaction_bytes: usize,
) -> Result<TransactionRecord<'_>, DecodeError> {
    scan::<_, ScanError>(row, TRANSACTION_SCALARS, |_, _| Ok(())).map_err(DecodeError::from)?;
    let message =
        Transaction::decode(row).map_err(|error| DecodeError::InvalidWire(Cause::from(error)))?;
    let transaction_hash = message
        .tx_hash
        .parse::<Txid>()
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    if message.raw_tx_hex.len() / 2 > max_transaction_bytes {
        return Err(DecodeError::InvalidField(Cause::Rejected));
    }
    let bytes = Vec::<u8>::from_hex(&message.raw_tx_hex)
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    consensus::deserialize::<bitcoin::Transaction>(&bytes)
        .map_err(|error| DecodeError::InvalidField(Cause::from(error)))?;
    Ok(TransactionRecord {
        original: row,
        transaction_hash,
    })
}

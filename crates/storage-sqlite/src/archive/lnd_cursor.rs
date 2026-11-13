#![doc = r" LND stream names and cursor values."]

use crate::api::StorageError;

use super::chain_checkpoint::SourceCursor;

#[doc = "Stream name of the invoice cursor."]
pub const LND_INVOICE_STREAM: &str = "lnd.invoices";
#[doc = "Stream name of the payment cursor."]
pub const LND_PAYMENT_STREAM: &str = "lnd.payments";
#[doc = "Stream name of the forward cursor."]
pub const LND_FORWARD_STREAM: &str = "lnd.forwards";
#[doc = "Stream name of the wallet transaction cursor."]
pub const LND_TRANSACTION_STREAM: &str = "lnd.transactions";

#[doc = "Stream name of the completed-sync marker."]
pub const LND_SYNC_STREAM: &str = "lnd.sync";

#[doc = "Marks that a sync reached the end of every stream it covers."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LndSyncMark {
    #[doc = "Completion time in Unix seconds."]
    pub completed_at: u64,
}

#[doc = "Invoice resume point: the highest add index already stored. Settlements arrive by re-reading"]
#[doc = "pending invoices from their own add index."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LndInvoiceCursor {
    #[doc = "Highest add index read."]
    pub add_index: u64,
}

#[doc = "Payment resume point: the node's `index_offset` after the last stored payment."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LndPaymentCursor {
    #[doc = "Highest payment index read."]
    pub index_offset: u64,
}

#[doc = "Forward resume point: the last stored timestamp and the keys already read in its second."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LndForwardCursor {
    #[doc = "Last stored forward timestamp in nanoseconds."]
    pub last_timestamp_ns: u64,
    #[doc = "Number of stored forwards inside the inclusive start second."]
    pub offset_in_second: u32,
}

#[doc = "Wallet transaction resume point: the highest confirmed height already stored."]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LndTransactionCursor {
    #[doc = "Height the next `GetTransactions` request starts at, inclusive."]
    pub start_height: u32,
}

pub(super) fn entry(stream: &str, words: &[u64]) -> SourceCursor {
    SourceCursor {
        stream: stream.to_owned(),
        cursor: words.iter().flat_map(|word| word.to_be_bytes()).collect(),
    }
}

pub(super) fn words<const N: usize>(bytes: &[u8], what: &str) -> Result<[u64; N], StorageError> {
    if bytes.len() != N.saturating_mul(8) {
        return Err(StorageError::InvalidInput(format!(
            "{what} has the wrong width"
        )));
    }
    let (chunks, _) = bytes.as_chunks::<8>();
    let mut decoded = [0_u64; N];
    for (word, chunk) in decoded.iter_mut().zip(chunks) {
        *word = u64::from_be_bytes(*chunk);
    }
    Ok(decoded)
}

impl LndInvoiceCursor {
    #[doc = "The cursor as a checkpoint entry."]
    #[must_use]
    pub fn entry(self) -> SourceCursor {
        entry(LND_INVOICE_STREAM, &[self.add_index])
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let [add_index] = words(bytes, "LND invoice cursor")?;
        Ok(Self { add_index })
    }
}

impl LndPaymentCursor {
    #[doc = "The cursor as a checkpoint entry."]
    #[must_use]
    pub fn entry(self) -> SourceCursor {
        entry(LND_PAYMENT_STREAM, &[self.index_offset])
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let [index_offset] = words(bytes, "LND payment cursor")?;
        Ok(Self { index_offset })
    }
}

impl LndForwardCursor {
    #[doc = "The cursor as a checkpoint entry."]
    #[must_use]
    pub fn entry(self) -> SourceCursor {
        entry(
            LND_FORWARD_STREAM,
            &[self.last_timestamp_ns, u64::from(self.offset_in_second)],
        )
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let [last_timestamp_ns, offset] = words(bytes, "LND forward cursor")?;
        Ok(Self {
            last_timestamp_ns,
            offset_in_second: u32::try_from(offset)
                .map_err(StorageError::invalid_because("LND forward cursor offset"))?,
        })
    }
}

impl LndTransactionCursor {
    #[doc = "The cursor as a checkpoint entry."]
    #[must_use]
    pub fn entry(self) -> SourceCursor {
        entry(LND_TRANSACTION_STREAM, &[u64::from(self.start_height)])
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let [height] = words(bytes, "LND transaction cursor")?;
        Ok(Self {
            start_height: u32::try_from(height).map_err(StorageError::invalid_because(
                "LND transaction cursor height",
            ))?,
        })
    }
}

impl LndSyncMark {
    #[doc = "The marker as a checkpoint entry."]
    #[must_use]
    pub fn entry(self) -> SourceCursor {
        entry(LND_SYNC_STREAM, &[self.completed_at])
    }

    pub(super) fn decode(bytes: &[u8]) -> Result<Self, StorageError> {
        let [completed_at] = words(bytes, "LND sync marker")?;
        Ok(Self { completed_at })
    }
}

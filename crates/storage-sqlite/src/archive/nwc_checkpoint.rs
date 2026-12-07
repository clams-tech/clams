#![doc = r" The NWC checkpoint value, its bounds and its write."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use clams_ledger::Revision;
use rusqlite::{Transaction, params};

use super::{
    chain_checkpoint::SourceCursor,
    chain_write::remove_row,
    checkpoint_transaction::CheckpointTransaction,
    cursor::{delete_cursor, upsert_cursor},
    full_pass::{FullPass, remove_unreturned, restamp_through},
    limits::check_bound,
};
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};
use crate::write::to_sql_u64;

#[doc = "Maximum transactions in a single NWC checkpoint."]
pub const MAX_NWC_CHECKPOINT_TRANSACTIONS: usize = 10_000;

#[doc = "Maximum bytes of one stored NWC transaction record."]
pub const MAX_NWC_RECORD_BYTES: usize = 64 * 1024;

#[doc = "Maximum transaction ids a cursor keeps for its boundary second."]
pub const MAX_NWC_CURSOR_IDS: usize = 128;

pub(super) const NWC_STREAM: &str = "nwc-transactions";
pub(super) const NWC_BACKFILL_STREAM: &str = "nwc-backfill";
const MAX_PROVIDER_ID_BYTES: usize = 256;

#[doc = "Provider direction of a stored NWC transaction."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NwcDirection {
    #[doc = "Funds received by the wallet."]
    Incoming,
    #[doc = "Funds sent by the wallet."]
    Outgoing,
    #[doc = "A direction outside the reviewed profile; the record keeps the provider's text."]
    Unsupported,
}

impl NwcDirection {
    const ALL: [Self; 3] = [Self::Incoming, Self::Outgoing, Self::Unsupported];

    pub(super) const fn code(self) -> i64 {
        match self {
            Self::Incoming => 1,
            Self::Outgoing => 2,
            Self::Unsupported => 3,
        }
    }

    pub(super) fn from_code(code: i64) -> Option<Self> {
        Self::ALL.into_iter().find(|value| value.code() == code)
    }
}

#[doc = "Provider lifecycle state of a stored NWC transaction."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NwcState {
    #[doc = "Created and not settled."]
    Pending,
    #[doc = "Funds held before settlement."]
    Accepted,
    #[doc = "Final settlement."]
    Settled,
    #[doc = "The outgoing attempt failed: never stored; this answer removes any stored row."]
    Failed,
    #[doc = "The payment request expired: never stored; this answer removes any stored row."]
    Expired,
    #[doc = "The payment or request was canceled: never stored; this answer removes any stored row."]
    Canceled,
    #[doc = "A state outside the reviewed profile; the record keeps the provider's text."]
    Unsupported,
}

impl NwcState {
    const ALL: [Self; 7] = [
        Self::Pending,
        Self::Accepted,
        Self::Settled,
        Self::Failed,
        Self::Expired,
        Self::Canceled,
        Self::Unsupported,
    ];

    pub(super) const fn code(self) -> i64 {
        match self {
            Self::Pending => 0,
            Self::Accepted => 1,
            Self::Settled => 2,
            Self::Failed => 3,
            Self::Expired => 4,
            Self::Canceled => 5,
            Self::Unsupported => 6,
        }
    }

    pub(super) fn from_code(code: i64) -> Option<Self> {
        Self::ALL.into_iter().find(|value| value.code() == code)
    }

    #[doc = "Whether the provider may still change the transaction (pending or accepted)."]
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Pending | Self::Accepted)
    }

    #[doc = "Whether the archive keeps a transaction in this state; a failed, expired or canceled one moved no value."]
    const fn is_stored(self) -> bool {
        !matches!(self, Self::Failed | Self::Expired | Self::Canceled)
    }
}

#[doc = "One NWC transaction as the wallet service last reported it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NwcTransaction {
    #[doc = "Native transaction id, or the provisional legacy BOLT11 key."]
    pub provider_id: Vec<u8>,
    #[doc = "Provider direction."]
    pub direction: NwcDirection,
    #[doc = "Provider lifecycle state."]
    pub state: NwcState,
    #[doc = "BOLT11 payment hash when the record carries one."]
    pub payment_hash: Option<[u8; 32]>,
    #[doc = "Exact amount in millisatoshis."]
    pub amount_msat: u64,
    #[doc = "Exact fee in millisatoshis; absent stays unknown."]
    pub fees_paid_msat: Option<u64>,
    #[doc = "Creation time in Unix seconds."]
    pub created_at: u64,
    #[doc = "Settlement time in Unix seconds."]
    pub settled_at: Option<u64>,
    #[doc = "The transaction's own JSON object as the wallet service sent it."]
    pub record: Vec<u8>,
}

#[doc = "The `created_at` the next list request starts from, with the ids already stored at it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NwcCursor {
    #[doc = "Unix second sent as `from` by the next request."]
    pub created_at: u64,
    #[doc = "Settled transaction ids stored at exactly `created_at`; a page made only of these is fully known."]
    pub ids: Vec<Vec<u8>>,
}

impl NwcCursor {
    pub(super) fn encode(&self) -> Result<SourceCursor, StorageError> {
        check_bound("NWC cursor ids", MAX_NWC_CURSOR_IDS, self.ids.len())?;
        let mut bytes = self.created_at.to_be_bytes().to_vec();
        for id in &self.ids {
            check_bound("NWC provider id bytes", MAX_PROVIDER_ID_BYTES, id.len())?;
            let length = u16::try_from(id.len()).map_err(StorageError::invalid_because(
                "NWC provider id length is out of range",
            ))?;
            bytes.extend_from_slice(&length.to_be_bytes());
            bytes.extend_from_slice(id);
        }
        Ok(SourceCursor {
            stream: NWC_STREAM.to_owned(),
            cursor: bytes,
        })
    }
}

#[doc = "Progress of a newest-first pass that has not yet reached the end of its window."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NwcBackfill {
    #[doc = "Newest `created_at` any page of the pass has returned."]
    pub newest: u64,
    #[doc = "Unix second every request of the pass ends at: the time the pass started."]
    pub until: u64,
    #[doc = "Rows the pass has already returned; the next request skips them with `offset`."]
    pub skip: u64,
}

impl NwcBackfill {
    pub(super) fn encode(self) -> SourceCursor {
        let mut bytes = self.newest.to_be_bytes().to_vec();
        bytes.extend_from_slice(&self.until.to_be_bytes());
        bytes.extend_from_slice(&self.skip.to_be_bytes());
        SourceCursor {
            stream: NWC_BACKFILL_STREAM.to_owned(),
            cursor: bytes,
        }
    }
}

#[doc = "What a checkpoint does to the stored backfill progress."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NwcBackfillUpdate {
    #[doc = "Store this progress."]
    Set(NwcBackfill),
    #[doc = "The pass reached the end of its window; remove the progress."]
    Clear,
    #[doc = "Leave the stored progress as it is: a full resync holds its own position in memory."]
    Keep,
}

#[doc = "Everything one round of NWC work commits at once."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NwcCheckpoint {
    #[doc = "Connection the checkpoint belongs to."]
    pub connection_id: ConnectionId,
    #[doc = "Transactions to insert or overwrite with the wallet service's latest answer; a failed, expired or canceled answer removes the stored row."]
    pub transactions: Vec<NwcTransaction>,
    #[doc = "Cursor to advance in the same commit."]
    pub cursor: Option<NwcCursor>,
    #[doc = "Backfill progress to store or clear in the same commit."]
    pub backfill: NwcBackfillUpdate,
    #[doc = "Bitcoin network the wallet reported in `get_info` for this session."]
    pub network: clams_source::BitcoinNetwork,
    #[doc = "The full resync pass this checkpoint belongs to, if any."]
    pub full_pass: Option<FullPass>,
}

fn validate_transaction(transaction: &NwcTransaction) -> Result<(), StorageError> {
    if transaction.provider_id.is_empty() || transaction.provider_id.len() > MAX_PROVIDER_ID_BYTES {
        return Err(StorageError::InvalidInput(
            "NWC transaction id must be 1 to 256 bytes".to_owned(),
        ));
    }
    check_bound(
        "NWC record bytes",
        MAX_NWC_RECORD_BYTES,
        transaction.record.len(),
    )
}

fn write_transaction(
    transaction: &Transaction<'_>,
    (connection_id, restamp): (ConnectionId, i64),
    row: &NwcTransaction,
) -> Result<usize, StorageError> {
    if !row.state.is_stored() {
        return remove_row(
            transaction,
            "nwc_transactions",
            connection_blob(connection_id),
            &row.provider_id,
        );
    }
    let optional =
        |value: Option<u64>, resource| value.map(|v| to_sql_u64(v, resource)).transpose();
    let amount = to_sql_u64(row.amount_msat, "NWC amount")?;
    let fees = optional(row.fees_paid_msat, "NWC fees")?;
    let created = to_sql_u64(row.created_at, "NWC creation time")?;
    let settled = optional(row.settled_at, "NWC settlement time")?;
    transaction
        .prepare_cached(
            "INSERT INTO nwc_transactions(connection_id, provider_id, direction, state, payment_hash, amount_msat, \
             fees_paid_msat, created_at, settled_at, record, revision) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET direction = excluded.direction, \
             state = excluded.state, payment_hash = excluded.payment_hash, amount_msat = excluded.amount_msat, \
             fees_paid_msat = excluded.fees_paid_msat, created_at = excluded.created_at, \
             settled_at = excluded.settled_at, record = excluded.record, revision = excluded.revision \
             WHERE direction IS NOT excluded.direction OR state IS NOT excluded.state OR payment_hash IS NOT excluded.payment_hash \
             OR amount_msat IS NOT excluded.amount_msat OR fees_paid_msat IS NOT excluded.fees_paid_msat \
             OR created_at IS NOT excluded.created_at OR settled_at IS NOT excluded.settled_at OR record IS NOT excluded.record \
             OR nwc_transactions.revision <= ?11",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection_blob(connection_id),
                row.provider_id,
                row.direction.code(),
                row.state.code(),
                row.payment_hash,
                amount,
                fees,
                created,
                settled,
                crate::codec::encode_record_blob(clams_source::RecordEncoding::Json, &row.record),
                restamp
            ])
        })
        .map_err(|error| map_sql_error("storing NWC transaction", error))
}

impl SqliteStorage {
    #[doc = "Commits one page of NWC transactions, the cursor and the reported network atomically."]
    #[doc = ""]
    #[doc = "One `BEGIN IMMEDIATE`, one root revision bump, one bump of the connection's"]
    #[doc = "`data_revision`, one commit. A transaction already stored is overwritten with this answer; when nothing changed no revision advances and nothing is committed."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects over-bound transactions and unregistered connections; any failure leaves every table unchanged."]
    pub fn write_nwc_checkpoint(
        &mut self,
        checkpoint: &NwcCheckpoint,
    ) -> Result<Revision, StorageError> {
        check_bound(
            "NWC checkpoint transactions",
            MAX_NWC_CHECKPOINT_TRANSACTIONS,
            checkpoint.transactions.len(),
        )?;
        checkpoint
            .transactions
            .iter()
            .try_for_each(validate_transaction)?;
        let cursor = checkpoint
            .cursor
            .as_ref()
            .map(NwcCursor::encode)
            .transpose()?;
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "writing NWC checkpoint",
            checkpoint.connection_id,
        )?;
        let restamp = restamp_through(checkpoint.full_pass)?;
        let mut rows = 0_usize;
        for row in &checkpoint.transactions {
            rows = rows.saturating_add(write_transaction(
                writer.transaction(),
                (checkpoint.connection_id, restamp),
                row,
            )?);
        }
        rows = rows.saturating_add(match &cursor {
            Some(cursor) => upsert_cursor(writer.transaction(), checkpoint.connection_id, cursor)?,
            None if checkpoint.full_pass.is_some_and(|pass| pass.finish) => {
                delete_cursor(writer.transaction(), checkpoint.connection_id, NWC_STREAM)?
            }
            None => 0,
        });
        rows = rows.saturating_add(match checkpoint.backfill {
            NwcBackfillUpdate::Set(backfill) => upsert_cursor(
                writer.transaction(),
                checkpoint.connection_id,
                &backfill.encode(),
            )?,
            NwcBackfillUpdate::Clear => delete_cursor(
                writer.transaction(),
                checkpoint.connection_id,
                NWC_BACKFILL_STREAM,
            )?,
            NwcBackfillUpdate::Keep => 0,
        });
        rows = rows.saturating_add(remove_unreturned(
            writer.transaction(),
            connection_blob(checkpoint.connection_id),
            checkpoint.full_pass,
        )?);
        rows = rows.saturating_add(super::source_network::write_network(
            writer.transaction(),
            checkpoint.connection_id,
            checkpoint.network.label(),
        )?);
        writer.record_rows(rows);
        writer.commit()
    }
}

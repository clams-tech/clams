#![doc = r" The Phoenixd checkpoint value, its bounds and its write."]

use crate::api::StorageError;
use clams_ledger::ConnectionId;
use rusqlite::{Transaction, params};

use super::{
    chain_checkpoint::SourceCursor,
    checkpoint_transaction::CheckpointTransaction,
    cursor::{delete_cursor, upsert_cursor},
    full_pass::{FullPass, remove_unreturned, restamp_through},
    limits::check_bound,
};
use crate::SqliteStorage;
use crate::codec::{connection_blob, map_sql_error};
use crate::write::to_sql_u64;
use clams_ledger::Revision;

#[doc = "Maximum payments in a single Phoenixd checkpoint."]
pub const MAX_PHOENIXD_CHECKPOINT_PAYMENTS: usize = 10_000;

#[doc = "Maximum bytes of one stored Phoenixd payment record."]
pub const MAX_PHOENIXD_RECORD_BYTES: usize = 256 * 1024;

const MAX_PROVIDER_ID_BYTES: usize = 128;
const MAX_SUBTYPE_BYTES: usize = 64;

#[doc = "Which Phoenixd payment list a payment or cursor belongs to."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PhoenixdDirection {
    #[doc = "`GET /payments/incoming`: received payments."]
    Incoming,
    #[doc = "`GET /payments/outgoing`: successful sent payments."]
    Outgoing,
}

impl PhoenixdDirection {
    pub(super) const fn code(self) -> i64 {
        match self {
            Self::Incoming => 1,
            Self::Outgoing => 2,
        }
    }

    pub(super) const fn from_code(code: i64) -> Option<Self> {
        match code {
            1 => Some(Self::Incoming),
            2 => Some(Self::Outgoing),
            _ => None,
        }
    }

    pub(super) const fn stream(self) -> &'static str {
        match self {
            Self::Incoming => "phoenixd-incoming",
            Self::Outgoing => "phoenixd-outgoing",
        }
    }

    pub(super) const fn traversal_stream(self) -> &'static str {
        match self {
            Self::Incoming => "phoenixd-incoming-traversal",
            Self::Outgoing => "phoenixd-outgoing-traversal",
        }
    }
}

#[doc = "One Phoenixd payment as the daemon last reported it, with lossless millisatoshi amounts and both second and millisecond timestamps."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhoenixdPayment {
    #[doc = "Native identity: the incoming payment hash or the outgoing payment UUID bytes."]
    pub provider_id: Vec<u8>,
    #[doc = "List the payment came from."]
    pub direction: PhoenixdDirection,
    #[doc = "Native `subType` label."]
    pub subtype: String,
    #[doc = "Whether the record is a structurally valid row of the pinned profile; unsupported rows keep zero amounts."]
    pub supported: bool,
    #[doc = "Payment hash, absent for payments that never used a Lightning invoice."]
    pub payment_hash: Option<[u8; 32]>,
    #[doc = "Native millisatoshi amount: received for incoming, sent including fees for outgoing."]
    pub amount_msat: u64,
    #[doc = "Exact fees in millisatoshis when reported."]
    pub fees_msat: Option<u64>,
    #[doc = "Creation time in Unix milliseconds."]
    pub created_at_ms: u64,
    #[doc = "Completion time in Unix milliseconds."]
    pub completed_at_ms: Option<u64>,
    #[doc = "The payment's own native JSON object."]
    pub record: Vec<u8>,
}

#[doc = "The newest `completed_at` fully fetched for one direction."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhoenixdCursor {
    #[doc = "List the cursor belongs to."]
    pub direction: PhoenixdDirection,
    #[doc = "Unix milliseconds the next request starts from."]
    pub completed_at_ms: u64,
}

impl PhoenixdCursor {
    pub(super) fn encode(self) -> SourceCursor {
        SourceCursor {
            stream: self.direction.stream().to_owned(),
            cursor: self.completed_at_ms.to_be_bytes().to_vec(),
        }
    }
}

#[doc = "Where an unfinished traversal of one direction continues."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhoenixdTraversal {
    #[doc = "Unix milliseconds every page of the traversal requests `from`."]
    pub from: u64,
    #[doc = "Phoenixd `offset` of the next page."]
    pub offset: u64,
    #[doc = "Newest `completed_at` seen so far, including the cursor the traversal started from."]
    pub newest: Option<u64>,
}

impl PhoenixdTraversal {
    fn encode(self, direction: PhoenixdDirection) -> SourceCursor {
        let mut cursor = Vec::with_capacity(24);
        cursor.extend_from_slice(&self.from.to_be_bytes());
        cursor.extend_from_slice(&self.offset.to_be_bytes());
        if let Some(newest) = self.newest {
            cursor.extend_from_slice(&newest.to_be_bytes());
        }
        SourceCursor {
            stream: direction.traversal_stream().to_owned(),
            cursor,
        }
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        let (from, rest) = bytes.split_first_chunk::<8>()?;
        let (offset, rest) = rest.split_first_chunk::<8>()?;
        let newest = match rest.split_first_chunk::<8>() {
            None if rest.is_empty() => None,
            Some((newest, [])) => Some(u64::from_be_bytes(*newest)),
            None | Some(_) => return None,
        };
        Some(Self {
            from: u64::from_be_bytes(*from),
            offset: u64::from_be_bytes(*offset),
            newest,
        })
    }
}

#[doc = "How a checkpoint moves its direction's traversal."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PhoenixdProgress {
    #[doc = "More pages remain; the next page, in this sync or a later one, continues here."]
    Continue(PhoenixdTraversal),
    #[doc = "The traversal ended on a short page: store the newest `completed_at`, when any, as the"]
    #[doc = "direction's cursor and clear the unfinished traversal."]
    Complete(Option<u64>),
    #[doc = "Store no position: a full resync holds its own position in memory until it completes."]
    Hold,
    #[doc = "A full resync of both directions completed: store each direction's newest `completed_at` as its"]
    #[doc = "cursor, remove the cursor of a direction that returned none, and clear both unfinished traversals."]
    Replace {
        #[doc = "Newest incoming `completed_at` the pass saw."]
        incoming: Option<u64>,
        #[doc = "Newest outgoing `completed_at` the pass saw."]
        outgoing: Option<u64>,
    },
}

#[doc = "Everything one page of Phoenixd work commits at once."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhoenixdCheckpoint {
    #[doc = "Connection the checkpoint belongs to."]
    pub connection_id: ConnectionId,
    #[doc = "Direction whose traversal the page belongs to."]
    pub direction: PhoenixdDirection,
    #[doc = "Payments to insert or overwrite with the daemon's latest answer."]
    pub payments: Vec<PhoenixdPayment>,
    #[doc = "Traversal position stored in the same commit."]
    pub progress: PhoenixdProgress,
    #[doc = "The full resync pass this checkpoint belongs to, if any."]
    pub full_pass: Option<FullPass>,
}

fn invalid(message: &str) -> StorageError {
    StorageError::InvalidInput(message.to_owned())
}

fn validate_payment(payment: &PhoenixdPayment) -> Result<(), StorageError> {
    if payment.provider_id.is_empty() || payment.provider_id.len() > MAX_PROVIDER_ID_BYTES {
        return Err(invalid("Phoenixd payment id must be 1 to 128 bytes"));
    }
    if payment.subtype.is_empty() || payment.subtype.len() > MAX_SUBTYPE_BYTES {
        return Err(invalid("Phoenixd payment subtype must be 1 to 64 bytes"));
    }
    check_bound(
        "Phoenixd record bytes",
        MAX_PHOENIXD_RECORD_BYTES,
        payment.record.len(),
    )
}

fn validate(checkpoint: &PhoenixdCheckpoint) -> Result<(), StorageError> {
    check_bound(
        "Phoenixd checkpoint payments",
        MAX_PHOENIXD_CHECKPOINT_PAYMENTS,
        checkpoint.payments.len(),
    )?;
    checkpoint.payments.iter().try_for_each(validate_payment)
}

fn write_payment(
    transaction: &Transaction<'_>,
    (connection_id, restamp): (ConnectionId, i64),
    payment: &PhoenixdPayment,
) -> Result<usize, StorageError> {
    let optional =
        |value: Option<u64>, resource| value.map(|v| to_sql_u64(v, resource)).transpose();
    let amount = to_sql_u64(payment.amount_msat, "Phoenixd amount")?;
    let fees = optional(payment.fees_msat, "Phoenixd fees")?;
    let created_ms = to_sql_u64(payment.created_at_ms, "Phoenixd creation time")?;
    let completed_ms = optional(payment.completed_at_ms, "Phoenixd completion time")?;
    let created_sec = to_sql_u64(payment.created_at_ms / 1000, "Phoenixd creation seconds")?;
    let completed_sec = optional(
        payment.completed_at_ms.map(|ms| ms / 1000),
        "Phoenixd completion seconds",
    )?;
    transaction
        .prepare_cached(
            "INSERT INTO phoenixd_payments(connection_id, provider_id, direction, subtype, supported, payment_hash, \
             amount_msat, fees_msat, created_at, completed_at, created_at_ms, completed_at_ms, record, revision) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1)) \
             ON CONFLICT(connection_id, provider_id) DO UPDATE SET direction = excluded.direction, \
             subtype = excluded.subtype, supported = excluded.supported, payment_hash = excluded.payment_hash, amount_msat = excluded.amount_msat, \
             fees_msat = excluded.fees_msat, created_at = excluded.created_at, completed_at = excluded.completed_at, \
             created_at_ms = excluded.created_at_ms, completed_at_ms = excluded.completed_at_ms, record = excluded.record, revision = excluded.revision \
             WHERE direction IS NOT excluded.direction OR subtype IS NOT excluded.subtype OR supported IS NOT excluded.supported \
             OR payment_hash IS NOT excluded.payment_hash OR amount_msat IS NOT excluded.amount_msat OR fees_msat IS NOT excluded.fees_msat \
             OR created_at_ms IS NOT excluded.created_at_ms OR completed_at_ms IS NOT excluded.completed_at_ms OR record IS NOT excluded.record \
             OR phoenixd_payments.revision <= ?14",
        )
        .and_then(|mut statement| {
            statement.execute(params![
                connection_blob(connection_id),
                payment.provider_id,
                payment.direction.code(),
                payment.subtype,
                payment.supported,
                payment.payment_hash,
                amount,
                fees,
                created_sec,
                completed_sec,
                created_ms,
                completed_ms,
                crate::codec::encode_record_blob(
                    clams_source::RecordEncoding::Json,
                    &payment.record,
                ),
                restamp
            ])
        })
        .map_err(|error| map_sql_error("storing Phoenixd payment", error))
}

fn write_progress(
    transaction: &Transaction<'_>,
    checkpoint: &PhoenixdCheckpoint,
) -> Result<usize, StorageError> {
    let (connection_id, direction) = (checkpoint.connection_id, checkpoint.direction);
    match checkpoint.progress {
        PhoenixdProgress::Continue(traversal) => {
            upsert_cursor(transaction, connection_id, &traversal.encode(direction))
        }
        PhoenixdProgress::Complete(newest) => {
            let stored = match newest {
                Some(completed_at_ms) => {
                    let cursor = PhoenixdCursor {
                        direction,
                        completed_at_ms,
                    };
                    upsert_cursor(transaction, connection_id, &cursor.encode())?
                }
                None => 0,
            };
            let cleared = delete_cursor(transaction, connection_id, direction.traversal_stream())?;
            Ok(stored.saturating_add(cleared))
        }
        PhoenixdProgress::Hold => Ok(0),
        PhoenixdProgress::Replace { incoming, outgoing } => {
            let mut changed = 0_usize;
            for (direction, newest) in [
                (PhoenixdDirection::Incoming, incoming),
                (PhoenixdDirection::Outgoing, outgoing),
            ] {
                let cursor = match newest {
                    Some(completed_at_ms) => upsert_cursor(
                        transaction,
                        connection_id,
                        &PhoenixdCursor {
                            direction,
                            completed_at_ms,
                        }
                        .encode(),
                    )?,
                    None => delete_cursor(transaction, connection_id, direction.stream())?,
                };
                let cleared =
                    delete_cursor(transaction, connection_id, direction.traversal_stream())?;
                changed = changed.saturating_add(cursor).saturating_add(cleared);
            }
            Ok(changed)
        }
    }
}

impl SqliteStorage {
    #[doc = "Commits one page of Phoenixd payments and its traversal position atomically."]
    #[doc = ""]
    #[doc = "One `BEGIN IMMEDIATE`, one root revision bump, one bump of the connection's"]
    #[doc = "`data_revision`, one commit. A payment already stored is overwritten with this answer; when nothing changed no revision advances and nothing is committed."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Rejects over-bound payments and unregistered connections; any failure leaves every table unchanged."]
    pub fn write_phoenixd_checkpoint(
        &mut self,
        checkpoint: &PhoenixdCheckpoint,
    ) -> Result<Revision, StorageError> {
        validate(checkpoint)?;
        let mut writer = CheckpointTransaction::begin(
            &mut self.connection,
            "writing Phoenixd checkpoint",
            checkpoint.connection_id,
        )?;
        let restamp = restamp_through(checkpoint.full_pass)?;
        let mut rows = 0_usize;
        for payment in &checkpoint.payments {
            rows = rows.saturating_add(write_payment(
                writer.transaction(),
                (checkpoint.connection_id, restamp),
                payment,
            )?);
        }
        rows = rows.saturating_add(write_progress(writer.transaction(), checkpoint)?);
        rows = rows.saturating_add(remove_unreturned(
            writer.transaction(),
            connection_blob(checkpoint.connection_id),
            checkpoint.full_pass,
        )?);
        writer.record_rows(rows);
        writer.commit()
    }
}

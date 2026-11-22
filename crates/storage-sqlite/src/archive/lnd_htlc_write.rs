#![doc = r" Writes of the per-channel HTLC rows that belong to a stored invoice or payment."]

use crate::api::StorageError;
use rusqlite::{Transaction, params};

use super::LndRecordKind;
use super::chain_write::{remove_row, run};
use super::lnd_records::LndHtlc;
use crate::write::to_sql_u64;

#[doc = r" Which record an HTLC row belongs to; the stored `kind` code."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum HtlcKind {
    #[doc = r" A settled invoice HTLC: value into the channel."]
    Invoice,
    #[doc = r" A succeeded payment attempt: value out of the channel."]
    Payment,
}

impl HtlcKind {
    pub(super) const fn code(self) -> i64 {
        match self {
            Self::Invoice => 0,
            Self::Payment => 1,
        }
    }

    #[doc = r" The record family this kind of HTLC belongs to."]
    pub(super) const fn record_kind(self) -> LndRecordKind {
        match self {
            Self::Invoice => LndRecordKind::Invoices,
            Self::Payment => LndRecordKind::Payments,
        }
    }
}

#[doc = "Withdraws one record and any per-channel HTLC rows that belong to it."]
pub(super) fn remove_record(
    transaction: &Transaction<'_>,
    kind: LndRecordKind,
    connection: [u8; 16],
    provider_id: &[u8],
) -> Result<usize, StorageError> {
    let (table, _, _) = super::lnd_records_read::record_table(kind);
    let removed = remove_row(transaction, table, connection, provider_id)?;
    let parent = match kind {
        LndRecordKind::Invoices => HtlcKind::Invoice,
        LndRecordKind::Payments => HtlcKind::Payment,
        LndRecordKind::Forwards
        | LndRecordKind::AllChannels
        | LndRecordKind::Channels(_)
        | LndRecordKind::ChannelMoves
        | LndRecordKind::ChainMoves
        | LndRecordKind::WalletOutputs => return Ok(removed),
    };
    replace_htlcs(
        transaction,
        (&connection, parent),
        provider_id,
        &[],
        removed,
    )
}

#[doc = r" Replaces the HTLC rows of one record when its own row `changed`, and returns `changed`."]
#[doc = r" An unchanged record keeps its rows, so an unchanged rewrite writes nothing."]
pub(super) fn replace_htlcs(
    transaction: &Transaction<'_>,
    (connection, kind): (&[u8; 16], HtlcKind),
    provider_id: &[u8],
    htlcs: &[LndHtlc],
    changed: usize,
) -> Result<usize, StorageError> {
    if changed == 0 {
        return Ok(0);
    }
    run(
        transaction,
        "replacing LND HTLC rows",
        "DELETE FROM ln_htlcs WHERE connection_id = ?1 AND kind = ?2 AND provider_id = ?3",
        params![connection, kind.code(), provider_id],
    )?;
    for (position, htlc) in (0_i64..).zip(htlcs) {
        run(
            transaction,
            "storing LND HTLC row",
            "INSERT INTO ln_htlcs(connection_id, kind, provider_id, position, channel_id, amount_msat, revision) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, (SELECT data_revision + 1 FROM root_state WHERE singleton = 1))",
            params![
                connection,
                kind.code(),
                provider_id,
                position,
                htlc.channel_id,
                to_sql_u64(htlc.amount_msat, "HTLC amount")?
            ],
        )?;
    }
    Ok(changed)
}

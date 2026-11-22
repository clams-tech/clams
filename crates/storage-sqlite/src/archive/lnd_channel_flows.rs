#![doc = r" Reads of each closed LND channel's archived HTLC and forward totals, the facts its running balance sums."]

use bitcoin::{OutPoint, Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use rusqlite::{Row, params};

use super::lnd_htlc_write::HtlcKind;
use super::lnd_records::LndChannelState;
use crate::SqliteStorage;
use crate::api::StorageError;
use crate::codec::{connection_blob, map_sql_error};

#[doc = r" One closed channel's opening push and the archived totals that crossed it, in millisatoshis."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LndClosedChannelFlows {
    #[doc = r" Funding outpoint."]
    pub funding: OutPoint,
    #[doc = r" Opening push in satoshis, when the archive saw the channel open."]
    pub push_sat: Option<u64>,
    #[doc = r" Settled invoice HTLCs that arrived on the channel."]
    pub received_msat: u64,
    #[doc = r" Succeeded payment attempts that left through the channel, fees included."]
    pub paid_msat: u64,
    #[doc = r" Settled forwards that arrived on the channel."]
    pub forwarded_in_msat: u64,
    #[doc = r" Settled forwards that left through the channel."]
    pub forwarded_out_msat: u64,
}

const CLOSED_FLOWS: &str = "SELECT c.funding_txid, c.funding_vout, c.push_sat, \
     (SELECT COALESCE(SUM(h.amount_msat), 0) FROM ln_htlcs h WHERE h.connection_id = c.connection_id AND h.channel_id = c.channel_id AND h.kind = ?3), \
     (SELECT COALESCE(SUM(h.amount_msat), 0) FROM ln_htlcs h WHERE h.connection_id = c.connection_id AND h.channel_id = c.channel_id AND h.kind = ?4), \
     (SELECT COALESCE(SUM(f.in_msat), 0) FROM ln_forwards f WHERE f.connection_id = c.connection_id AND f.in_channel = c.channel_id AND f.state = 1), \
     (SELECT COALESCE(SUM(f.out_msat), 0) FROM ln_forwards f WHERE f.connection_id = c.connection_id AND f.out_channel = c.channel_id AND f.state = 1) \
     FROM ln_channels c WHERE c.connection_id = ?1 AND c.state = ?2 AND c.channel_id IS NOT NULL AND c.funding_txid IS NOT NULL \
     ORDER BY c.provider_id";

const CLOSED_FLOWS_CHANGED: &str = "SELECT EXISTS(SELECT 1 FROM ln_channels c \
     WHERE c.connection_id = ?1 AND c.state = ?2 AND c.channel_id IS NOT NULL AND ( \
     EXISTS(SELECT 1 FROM ln_htlcs h WHERE h.connection_id = ?1 AND h.channel_id = c.channel_id AND h.revision > ?3) \
     OR EXISTS(SELECT 1 FROM ln_forwards f WHERE f.connection_id = ?1 AND f.in_channel = c.channel_id AND f.revision > ?3) \
     OR EXISTS(SELECT 1 FROM ln_forwards f WHERE f.connection_id = ?1 AND f.out_channel = c.channel_id AND f.revision > ?3)))";

impl SqliteStorage {
    #[doc = r" The opening push and archived HTLC and forward totals of every closed channel of `connection_id`"]
    #[doc = r" whose row names its short channel id, in provider id order."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails on database errors, a total above `i64::MAX` or malformed stored rows."]
    pub fn lnd_closed_channel_flows(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Vec<LndClosedChannelFlows>, StorageError> {
        let read = |error| map_sql_error("reading LND closed channel totals", error);
        let mut statement = self.connection.prepare_cached(CLOSED_FLOWS).map_err(read)?;
        let rows = statement
            .query_map(
                params![
                    connection_blob(connection_id),
                    LndChannelState::Closed.code(),
                    HtlcKind::Invoice.code(),
                    HtlcKind::Payment.code()
                ],
                stored,
            )
            .map_err(read)?;
        rows.map(|row| flows(row.map_err(read)?)).collect()
    }

    #[doc = r" Whether an HTLC or forward stored after `after_revision` crossed a channel `connection_id` reports"]
    #[doc = r" closed: the close's released balance then changed."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails on database errors."]
    pub fn lnd_closed_channel_flows_changed(
        &self,
        connection_id: ConnectionId,
        after_revision: u64,
    ) -> Result<bool, StorageError> {
        self.connection
            .query_row(
                CLOSED_FLOWS_CHANGED,
                params![
                    connection_blob(connection_id),
                    LndChannelState::Closed.code(),
                    after_revision
                ],
                |row| row.get(0),
            )
            .map_err(|error| map_sql_error("checking LND closed channel totals", error))
    }
}

type StoredFlows = (Vec<u8>, u32, Option<u64>, [u64; 4]);

fn stored(row: &Row<'_>) -> rusqlite::Result<StoredFlows> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        [row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?],
    ))
}

fn flows(
    (txid, vout, push_sat, totals): StoredFlows,
) -> Result<LndClosedChannelFlows, StorageError> {
    let txid = Txid::from_slice(&txid).map_err(|error| {
        StorageError::Corruption(format!(
            "stored LND channel funding transaction id is invalid: {error}"
        ))
    })?;
    let [
        received_msat,
        paid_msat,
        forwarded_in_msat,
        forwarded_out_msat,
    ] = totals;
    Ok(LndClosedChannelFlows {
        funding: OutPoint::new(txid, vout),
        push_sat,
        received_msat,
        paid_msat,
        forwarded_in_msat,
        forwarded_out_msat,
    })
}

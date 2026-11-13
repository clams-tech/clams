#![doc = "Compact native channel identities and transaction anchors from the report snapshot."]

use crate::codec::{connection_blob, map_sql_error};
use crate::{
    LndChannelState, SqliteJournalRead,
    api::{ConnectionKind, StorageError},
};
use bitcoin::{OutPoint, Txid, hashes::Hash as _};
use clams_ledger::ConnectionId;
use clams_source::{
    OriginalPayload, RecordEncoding,
    routing::{ChannelRecordKind, decode_channel_record},
};
use rusqlite::params;

#[doc = "One retained channel's funding identity, native aliases and lifecycle transaction references."]
pub struct LightningChannel {
    #[doc = "Funding outpoint identifying this channel."]
    pub funding: OutPoint,
    #[doc = "The node's current channel state."]
    pub state: LndChannelState,
    #[doc = "Exact native IDs and aliases, without inferred ownership."]
    pub aliases: Vec<Vec<u8>>,
    #[doc = "Transactions the channel record explicitly names."]
    pub transactions: Vec<Txid>,
}

impl SqliteJournalRead<'_> {
    #[doc = "Reads channel identities once, retaining compact facts instead of provider bodies."]
    #[doc = "# Errors"]
    #[doc = "Returns malformed native records, stored-data decoding or SQLite failures."]
    pub fn channel_catalogue(
        &self,
        node: ConnectionId,
    ) -> Result<Vec<LightningChannel>, StorageError> {
        let cln = self
            .view
            .connection(node)?
            .is_some_and(|connection| connection.kind == ConnectionKind::CoreLn);
        let mut statement = self.view.connection.prepare_cached("SELECT funding_txid,funding_vout,state,channel_id,closing_txid,record FROM ln_channels WHERE connection_id=?1 AND funding_txid IS NOT NULL AND funding_vout IS NOT NULL ORDER BY provider_id").map_err(read)?;
        let mut rows = statement
            .query(params![connection_blob(node)])
            .map_err(read)?;
        let mut channels = Vec::new();
        while let Some(row) = rows.next().map_err(read)? {
            let funding = OutPoint::new(
                txid(&row.get::<_, Vec<u8>>(0).map_err(read)?)?,
                row.get(1).map_err(read)?,
            );
            let state = if row.get::<_, i64>(2).map_err(read)? == 0 {
                LndChannelState::Open
            } else {
                LndChannelState::Closed
            };
            let mut aliases = row
                .get::<_, Option<Vec<u8>>>(3)
                .map_err(read)?
                .into_iter()
                .collect::<Vec<_>>();
            let mut transactions = vec![funding.txid];
            if let Some(closing) = row.get::<_, Option<Vec<u8>>>(4).map_err(read)? {
                transactions.push(txid(&closing)?);
            }
            if cln {
                let bytes: Vec<u8> = row.get(5).map_err(read)?;
                let record = crate::archive::decode_record(&bytes)?;
                let length = record.bytes.len();
                let payload = OriginalPayload::new(record.bytes, RecordEncoding::Json);
                let kind = if state == LndChannelState::Open {
                    ChannelRecordKind::ClnPeerChannel
                } else {
                    ChannelRecordKind::ClnClosedChannel
                };
                let native = decode_channel_record(&payload, kind, length).map_err(|error| {
                    StorageError::backend("decoding native channel identity", error)
                })?;
                if let Some(identity) = native.cln_identity() {
                    aliases.push(identity.channel_id.to_string().into_bytes());
                    aliases.extend(
                        identity
                            .aliases
                            .iter()
                            .map(|alias| alias.as_bytes().to_vec()),
                    );
                }
                transactions.extend(native.transaction_ids());
            }
            channels.push(LightningChannel {
                funding,
                state,
                aliases,
                transactions,
            });
        }
        Ok(channels)
    }
}

pub(super) fn txid(bytes: &[u8]) -> Result<Txid, StorageError> {
    Txid::from_slice(bytes).map_err(StorageError::corrupt_because(
        "invalid native channel transaction identity",
    ))
}
fn read(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading native channel catalogue", error)
}

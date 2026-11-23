#![doc = "Reads retained channel lineage and node issue involvement from one journal snapshot."]

mod catalogue;
pub use catalogue::LightningChannel;

use super::SqliteJournalRead;
use crate::codec::{connection_blob, map_sql_error};
use crate::{LndHtlc, api::StorageError};
use clams_ledger::{ConnectionId, JournalId};
use rusqlite::{params, params_from_iter, types::Value};
use std::collections::BTreeMap;

#[doc = "Retained native channel legs and transaction identity for one journal."]
#[derive(Default)]
pub struct JournalChannelFacts {
    #[doc = "Exact received HTLC and forwarding legs."]
    pub incoming: Vec<LndHtlc>,
    #[doc = "Exact sent HTLC and forwarding legs, including their fees."]
    pub outgoing: Vec<LndHtlc>,
    #[doc = "On-chain transaction of a channel lifecycle journal."]
    pub transaction: Option<bitcoin::Txid>,
}

impl SqliteJournalRead<'_> {
    #[doc = "Whether retained issues involve this node's Lightning records or channel transactions within the period."]
    #[doc = "Transaction membership and time come from existing channel references and dated transaction movements, independently of the issue's display owner."]
    #[doc = "# Errors"]
    #[doc = "Returns stored identity decoding or SQLite errors."]
    pub fn has_lightning_issues(
        &self,
        node: ConnectionId,
        asset: clams_ledger::AssetId,
        from: clams_ledger::DateTime<clams_ledger::Utc>,
        to: clams_ledger::DateTime<clams_ledger::Utc>,
    ) -> Result<bool, StorageError> {
        let configuration = self.view.connection_configuration(node)?;
        let network = super::metadata::connections::connection_network(
            configuration
                .as_ref()
                .and_then(|c| c.configuration.settings.as_ref()),
            crate::archive::stored_network(&self.view.connection, node)?,
        );
        let partition = network
            .as_deref()
            .map(|network| crate::lightning_partition(network, asset));
        let node_prefix = format!("{node}:");
        let channel_transactions = channel_transactions(&self.view.connection, node, from, to)?;
        let sql = format!(
            "WITH channel_tx(unit) AS ({channel_transactions}), \
            dated AS (SELECT * FROM movements WHERE connection_id=?1 AND (occurred_at,0)>=(?4,?5) AND (occurred_at,0)<(?6,?7)), \
            transactions(unit) AS (SELECT j.unit_key FROM journals j JOIN postings p ON p.journal_key=j.journal_key WHERE j.unit_kind={bitcoin} AND p.instrument_key IN (SELECT instrument_key FROM instruments WHERE connection_id=?1) AND j.kind IN ('channel.open','channel.close','channel.htlc_resolution','channel.penalty','channel.splice') AND (j.timestamp_seconds,j.timestamp_nanos)>=(?4,?5) AND (j.timestamp_seconds,j.timestamp_nanos)<(?6,?7) \
            UNION SELECT CAST(unit AS BLOB) FROM channel_tx), \
            candidates AS (SELECT unit_kind,unit_key,substr(CAST(unit_key AS TEXT),length(?2)+1) AS record FROM issues WHERE connection_id=?1 OR (unit_kind={record} AND substr(unit_key,1,length(?2))=CAST(?2 AS BLOB)) OR (unit_kind={hash} AND substr(unit_key,1,length(?3))=CAST(?3 AS BLOB)) OR (unit_kind={bitcoin} AND EXISTS(SELECT 1 FROM transactions t WHERE unit_key=CAST(?8||':'||t.unit AS BLOB)))) \
            SELECT unit_kind,unit_key,CASE unit_kind \
            WHEN {record} THEN EXISTS(SELECT 1 FROM dated m WHERE substr(unit_key,1,length(?2))=CAST(?2 AS BLOB) AND m.connection_id=?1 AND m.origin_kind=CASE substr(record,1,instr(record,':')-1) WHEN 'invoices' THEN {invoice} WHEN 'payments' THEN {payment} WHEN 'forwards' THEN {forward} WHEN 'channel_movements' THEN {channel_move} WHEN 'chain_movements' THEN {chain_move} WHEN 'channels' THEN {channel} WHEN 'open_channels' THEN {channel} WHEN 'closed_channels' THEN {channel} WHEN 'nwc' THEN {nwc} WHEN 'phoenixd' THEN {phoenixd} END AND ((substr(record,1,instr(record,':')-1) IN ('nwc','phoenixd') AND lower(hex(m.origin_id))=substr(record,instr(record,':')+1)) OR (substr(record,1,instr(record,':')-1) NOT IN ('nwc','phoenixd') AND m.origin_id=CAST(substr(record,instr(record,':')+1) AS BLOB)))) \
            WHEN {hash} THEN EXISTS(SELECT 1 FROM dated m JOIN movement_link_keys k ON k.movement_key=m.movement_key WHERE m.connection_id=?1 AND k.key_kind={hash_key} AND unit_key=CAST(?3||k.key AS BLOB)) \
            WHEN {bitcoin} THEN EXISTS(SELECT 1 FROM transactions t WHERE unit_key=CAST(?8||':'||t.unit AS BLOB)) ELSE 0 END FROM candidates",
            bitcoin = crate::UNIT_KIND_BITCOIN_TX,
            record = crate::UNIT_KIND_LIGHTNING_RECORD,
            hash = crate::UNIT_KIND_LIGHTNING_HASH,
            hash_key = crate::MovementLinkKind::PaymentHash.code(),
            invoice = crate::LN_INVOICE_ORIGIN,
            payment = crate::LN_PAYMENT_ORIGIN,
            forward = crate::LN_FORWARD_ORIGIN,
            channel_move = crate::LN_CHANNEL_MOVE_ORIGIN,
            chain_move = crate::LN_CHAIN_MOVE_ORIGIN,
            channel = crate::LN_CHANNEL_ORIGIN,
            nwc = crate::NWC_TRANSACTION_ORIGIN,
            phoenixd = crate::PHOENIXD_PAYMENT_ORIGIN
        );
        let mut statement = self.view.connection.prepare_cached(&sql).map_err(read)?;
        let mut rows = statement
            .query(params![
                connection_blob(node),
                node_prefix,
                partition,
                from.timestamp(),
                from.timestamp_subsec_nanos(),
                to.timestamp(),
                to.timestamp_subsec_nanos(),
                network
            ])
            .map_err(read)?;
        let mut affects = false;
        while let Some(row) = rows.next().map_err(read)? {
            let kind: i64 = row.get(0).map_err(read)?;
            let key: Vec<u8> = row.get(1).map_err(read)?;
            match kind {
                crate::UNIT_KIND_LIGHTNING_HASH => crate::journal::lightning_issue_key(&key)?,
                crate::UNIT_KIND_LIGHTNING_RECORD => {
                    crate::journal::record_unit_of_observation(&key).ok_or_else(|| {
                        StorageError::Corruption("invalid Lightning record issue key".into())
                    })?;
                }
                crate::UNIT_KIND_BITCOIN_TX => {
                    let (_, txid) = crate::journal::bitcoin_issue_unit(&key).ok_or_else(|| {
                        StorageError::Corruption("invalid Bitcoin issue key".into())
                    })?;
                    txid.parse::<bitcoin::Txid>()
                        .map_err(StorageError::corrupt_because(
                            "invalid Bitcoin issue transaction",
                        ))?;
                }
                _ => {}
            }
            affects |= row.get::<_, bool>(2).map_err(read)?;
        }
        Ok(affects)
    }

    #[doc = "Reads existing native lineage once per journal batch; no facts are persisted or inferred from line names."]
    #[doc = "# Errors"]
    #[doc = "Returns stored-data decoding or SQLite errors."]
    pub fn channel_facts(
        &self,
        ids: &[JournalId],
        node: ConnectionId,
    ) -> Result<BTreeMap<JournalId, JournalChannelFacts>, StorageError> {
        let mut result: BTreeMap<JournalId, JournalChannelFacts> = BTreeMap::new();
        let node_prefix = format!("{node}:");
        for chunk in ids.chunks(CHANNEL_FACTS_CHUNK) {
            self.channel_facts_chunk(chunk, node, &node_prefix, &mut result)?;
        }
        Ok(result)
    }

    fn channel_facts_chunk(
        &self,
        ids: &[JournalId],
        node: ConnectionId,
        node_prefix: &str,
        result: &mut BTreeMap<JournalId, JournalChannelFacts>,
    ) -> Result<(), StorageError> {
        let (cte, params) = selected(ids, node, node_prefix);
        let sql = format!(
            "{cte} SELECT r.journal_id,h.kind,h.channel_id,h.amount_msat FROM records r \
            CROSS JOIN ln_htlcs h ON h.connection_id=:node AND h.kind=CASE r.kind WHEN 'lightning-invoice' THEN 0 ELSE 1 END AND h.provider_id=r.provider_id \
            UNION ALL SELECT s.journal_id,0,f.in_channel,f.in_msat FROM selected s CROSS JOIN ln_forwards f ON f.connection_id=:node AND f.provider_id=s.provider_id \
            WHERE s.kind='lightning-forward' AND s.unit_kind={record} AND s.provider_id IS NOT NULL AND s.unit_key=CAST(:node_prefix||s.provider_id AS BLOB) AND f.in_channel IS NOT NULL \
            UNION ALL SELECT s.journal_id,1,f.out_channel,f.out_msat FROM selected s CROSS JOIN ln_forwards f ON f.connection_id=:node AND f.provider_id=s.provider_id \
            WHERE s.kind='lightning-forward' AND s.unit_kind={record} AND s.provider_id IS NOT NULL AND s.unit_key=CAST(:node_prefix||s.provider_id AS BLOB) AND f.out_channel IS NOT NULL AND f.out_msat IS NOT NULL \
            UNION ALL SELECT journal_id,0,channel_id,credit_msat FROM native WHERE kind='lightning-invoice' AND credit_msat>0 \
            UNION ALL SELECT journal_id,1,channel_id,debit_msat FROM native WHERE kind IN ('lightning-payment','lightning-payment-part') AND debit_msat>0 \
            UNION ALL SELECT journal_id,2,unit_key,0 FROM selected WHERE unit_kind={bitcoin}",
            record = crate::UNIT_KIND_LIGHTNING_RECORD,
            bitcoin = crate::UNIT_KIND_BITCOIN_TX
        );
        let mut statement = self.view.connection.prepare(&sql).map_err(read)?;
        let rows = statement
            .query_map(params_from_iter(params.iter()), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, u64>(3)?,
                ))
            })
            .map_err(read)?;
        for row in rows {
            let (id, side, bytes, amount_msat) = row.map_err(read)?;
            let facts = result.entry(journal_id(&id)?).or_default();
            if side == 2 {
                let text = std::str::from_utf8(&bytes).map_err(StorageError::corrupt_because(
                    "journal transaction unit is not text",
                ))?;
                let txid = text.parse().map_err(StorageError::corrupt_because(
                    "journal transaction unit is invalid",
                ))?;
                facts.transaction = Some(txid);
            } else if side == 0 {
                facts.incoming.push(LndHtlc {
                    channel_id: bytes,
                    amount_msat,
                });
            } else {
                facts.outgoing.push(LndHtlc {
                    channel_id: bytes,
                    amount_msat,
                });
            }
        }
        Ok(())
    }
}

const CHANNEL_FACTS_CHUNK: usize = 400;

fn selected(ids: &[JournalId], node: ConnectionId, node_prefix: &str) -> (String, Vec<Value>) {
    let values = std::iter::repeat_n("(?,?)", ids.len())
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "WITH ids(journal_id,provider_id) AS (VALUES {values}), selected AS (SELECT j.journal_id,j.canonical_kind AS kind,j.unit_kind,j.unit_key,ids.provider_id FROM ids CROSS JOIN journals j ON j.journal_id=ids.journal_id), \
        records AS (SELECT s.journal_id,s.kind,s.provider_id,m.movement_key FROM selected s CROSS JOIN movements m ON m.connection_id=:node AND m.movement_id=CAST(char(CASE s.kind WHEN 'lightning-invoice' THEN {invoice} ELSE {payment} END)||s.provider_id AS BLOB) WHERE s.provider_id IS NOT NULL AND s.kind IN ('lightning-invoice','lightning-payment','lightning-payment-part')), \
        native AS (SELECT DISTINCT r.journal_id,r.kind,c.provider_id,c.channel_id,c.credit_msat,c.debit_msat FROM records r \
        CROSS JOIN movement_link_keys origin ON origin.movement_key=r.movement_key AND origin.key_kind={hash_key} \
        CROSS JOIN movement_link_keys k ON k.key_kind=origin.key_kind AND k.key=origin.key \
        CROSS JOIN movements m ON m.movement_key=k.movement_key AND m.connection_id=:node AND m.origin_kind={channel_move} \
        CROSS JOIN ln_channel_moves c ON c.connection_id=m.connection_id AND c.provider_id=m.origin_id \
        LEFT JOIN ln_payments p ON p.connection_id=:node AND p.provider_id=r.provider_id WHERE c.channel_id IS NOT NULL AND (r.kind!='lightning-payment-part' OR (p.group_id=c.group_id AND p.part_id=c.part_id)))",
        hash_key = crate::MovementLinkKind::PaymentHash.code(),
        channel_move = crate::LN_CHANNEL_MOVE_ORIGIN,
        invoice = crate::LN_INVOICE_ORIGIN,
        payment = crate::LN_PAYMENT_ORIGIN
    );
    let prefix_bytes = node_prefix.as_bytes();
    let params = ids
        .iter()
        .flat_map(|id| {
            let record_key = crate::journal::unit_of_journal("", "", id.as_str()).1;
            let provider = record_key
                .strip_prefix(prefix_bytes)
                .map_or(Value::Null, |rest| Value::Blob(rest.to_vec()));
            [Value::Text(id.to_string()), provider]
        })
        .chain([
            Value::Blob(connection_blob(node).to_vec()),
            Value::Text(node_prefix.to_owned()),
        ])
        .collect();
    (sql, params)
}

fn journal_id(value: &str) -> Result<JournalId, StorageError> {
    JournalId::new(value).map_err(StorageError::corrupt_because(
        "invalid channel journal identity",
    ))
}

fn read(error: rusqlite::Error) -> StorageError {
    map_sql_error("reading Lightning report facts", error)
}

fn channel_transactions(
    connection: &rusqlite::Connection,
    node: ConnectionId,
    from: clams_ledger::DateTime<clams_ledger::Utc>,
    to: clams_ledger::DateTime<clams_ledger::Utc>,
) -> Result<String, StorageError> {
    let sql = format!(
        "WITH channel_tx(txid) AS (SELECT funding_txid FROM ln_channels WHERE connection_id=?1 UNION SELECT closing_txid FROM ln_channels WHERE connection_id=?1 AND closing_txid IS NOT NULL) SELECT c.txid FROM channel_tx c WHERE EXISTS(SELECT 1 FROM movements m JOIN movement_link_keys k ON k.movement_key=m.movement_key WHERE m.connection_id=?1 AND (m.occurred_at,0)>=(?2,?3) AND (m.occurred_at,0)<(?4,?5) AND k.key_kind={} AND k.key=c.txid AND m.origin_kind!={})",
        crate::MovementLinkKind::Txid.code(),
        crate::LN_CHANNEL_ORIGIN
    );
    let mut statement = connection.prepare_cached(&sql).map_err(read)?;
    let rows = statement
        .query_map(
            params![
                connection_blob(node),
                from.timestamp(),
                from.timestamp_subsec_nanos(),
                to.timestamp(),
                to.timestamp_subsec_nanos()
            ],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .map_err(read)?;
    let mut values = Vec::new();
    for row in rows {
        values.push(format!("('{}')", catalogue::txid(&row.map_err(read)?)?));
    }
    Ok(if values.is_empty() {
        "SELECT NULL WHERE 0".to_owned()
    } else {
        format!("VALUES {}", values.join(","))
    })
}

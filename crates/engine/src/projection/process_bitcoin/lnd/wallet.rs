#![doc = "The archived LND wallet facts the Bitcoin archive writes beside each attached transaction."]

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Network, Transaction, Txid};
use clams_bitcoin::archive::{ArchiveEvidence, ArchiveOutPoint, ArchiveSpentOutput};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::{HistoryEntry, LndWalletRow, SqliteStorage};

use super::invalid;
use crate::{
    ProjectionError,
    cause::because,
    projection::lnd_bitcoin_archive::{
        LndArchivedTransaction, LndWalletArchiveLimits, archived_wallet_records,
    },
};
use clams_bitcoin::archive::BitcoinArchiveRecord;

type Answers = BTreeMap<Txid, Vec<(u32, bool)>>;

pub(in crate::projection::process_bitcoin) struct WalletFacts {
    outputs: Answers,
    inputs: Answers,
    wallet: BTreeMap<Txid, LndWalletRow>,
    lifecycle: BTreeSet<Txid>,
}

impl WalletFacts {
    pub(in crate::projection::process_bitcoin) fn load(
        store: &SqliteStorage,
        connection_id: ConnectionId,
        max_payload_bytes: usize,
    ) -> Result<Self, ProjectionError> {
        let source = ProjectionError::SourceStorage;
        let mut outputs = Answers::new();
        for answer in store.lnd_output_assertions(connection_id).map_err(source)? {
            outputs
                .entry(answer.txid)
                .or_default()
                .push((answer.vout, answer.owned));
        }
        let mut inputs = Answers::new();
        for answer in store.lnd_input_assertions(connection_id).map_err(source)? {
            inputs
                .entry(answer.txid)
                .or_default()
                .push((answer.vin, answer.owned));
        }
        let wallet = store
            .lnd_wallet_rows(connection_id)
            .map_err(source)?
            .into_iter()
            .map(|row| (row.txid, row))
            .collect();
        let lifecycle = crate::connections::lnd::chain_fill::lifecycle_transactions(
            store,
            connection_id,
            max_payload_bytes,
        )
        .map_err(because(invalid(
            "LND channel rows could not be read for their transactions",
        )))?;
        Ok(Self {
            outputs,
            inputs,
            wallet,
            lifecycle,
        })
    }

    #[doc = "Whether `txid` is a node wallet row or a transaction a channel row names, rather than one only a peer's HTLC spend names."]
    pub(in crate::projection::process_bitcoin) fn retains(&self, txid: &Txid) -> bool {
        self.wallet.contains_key(txid) || self.lifecycle.contains(txid)
    }

    #[doc = "The transaction id text of the transaction record `evidence` names, when `wallet_source` wrote it."]
    pub(in crate::projection::process_bitcoin) fn row_txid<'a>(
        wallet_source: &str,
        evidence: &'a ArchiveEvidence,
    ) -> Option<&'a str> {
        if evidence.source != wallet_source {
            return None;
        }
        evidence.record.strip_prefix("wallet-transaction:")
    }

    #[doc = "The channel transactions the channel rows name, which the node's wallet may not list."]
    pub(in crate::projection::process_bitcoin) const fn lifecycle(&self) -> &BTreeSet<Txid> {
        &self.lifecycle
    }

    #[doc = "The archive records of `entry`, or none when it is a transaction only a peer's HTLC spend names."]
    pub(in crate::projection::process_bitcoin) fn records(
        &self,
        store: &SqliteStorage,
        (network, wallet_source, provider_source): (Network, &str, &str),
        limits: LndWalletArchiveLimits,
        entry: &HistoryEntry,
    ) -> Result<Vec<BitcoinArchiveRecord>, ProjectionError> {
        if !self.retains(&entry.txid) {
            return Ok(Vec::new());
        }
        let row = self.wallet.get(&entry.txid);
        let answers = |found: &Answers| found.get(&entry.txid).cloned().unwrap_or_default();
        let (outputs, inputs) = (answers(&self.outputs), answers(&self.inputs));
        let block = match row {
            Some(row) => row.block_hash.zip(
                row.timestamp
                    .map(|time| i64::try_from(time).unwrap_or(i64::MAX))
                    .or_else(|| entry.block.map(|block| i64::from(block.time))),
            ),
            None => entry.block.map(|block| (block.hash, i64::from(block.time))),
        };
        let spent =
            spent_outputs(store, network, &entry.bytes).map_err(ProjectionError::SourceStorage)?;
        let txid = entry.txid.to_string();
        archived_wallet_records(
            &LndArchivedTransaction {
                wallet_evidence: ArchiveEvidence {
                    source: wallet_source.to_owned(),
                    record: format!("wallet-transaction:{txid}"),
                },
                row_evidence: ArchiveEvidence {
                    source: provider_source.to_owned(),
                    record: format!("lnd-transaction:{txid}"),
                },
                txid: entry.txid,
                raw: &entry.bytes,
                height: entry.height,
                listed_by_node: row.is_some(),
                block,
                ownership: &outputs,
                inputs: &inputs,
                spent,
            },
            limits,
        )
    }
}

fn spent_outputs(
    store: &SqliteStorage,
    network: Network,
    bytes: &[u8],
) -> Result<Option<Vec<ArchiveSpentOutput>>, StorageError> {
    let transaction: Transaction = bitcoin::consensus::deserialize(bytes)
        .map_err(|error| StorageError::Corruption(error.to_string()))?;
    let mut outputs = Vec::new();
    for input in transaction
        .input
        .iter()
        .filter(|input| !input.previous_output.is_null())
    {
        let point = input.previous_output;
        let Some((value_sats, script_pubkey)) =
            store.chain_prevout(network, point.txid, point.vout)?
        else {
            return Ok(None);
        };
        outputs.push(ArchiveSpentOutput {
            outpoint: ArchiveOutPoint {
                txid: point.txid.to_string(),
                vout: point.vout,
            },
            value_sats,
            script_pubkey,
        });
    }
    Ok(Some(outputs).filter(|outputs| !outputs.is_empty()))
}

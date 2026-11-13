#![doc = "Streams a connection's chain archive into Bitcoin archive records."]

use std::collections::VecDeque;

use bitcoin::{BlockHash, Txid, hashes::Hash as _};
use clams_bitcoin::archive::{
    ArchiveEvidence, ArchiveSourceWallet, BitcoinArchiveRecord, BitcoinArchiveScope,
    ConfirmationInput, SupportInput, TransactionInput,
};
use clams_source::{OriginalPayload, RecordEncoding, Timestamp};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::{HistoryEntry, SqliteStorage};

use super::{
    ownership::ownership_records,
    scope::{ChainArchiveScope, HistoryCoverage},
};

#[doc = "Rows read per page while streaming a connection's archive."]
const PAGE_ROWS: usize = 100;

#[doc = "Why the archive could not be turned into archive records."]
#[derive(Debug, thiserror::Error)]
pub(crate) enum ChainArchiveError {
    #[error("chain archive storage failed: {0}")]
    Storage(#[from] StorageError),
    #[error("chain archive evidence could not be encoded: {0}")]
    Payload(#[from] serde_json::Error),
    #[error("chain archive block time is out of range: {0}")]
    BlockTime(#[source] clams_source::TimestampError),
    #[error("confirmed archive transaction has no stored header")]
    MissingHeader,
}

enum Phase {
    Ownership { after: Option<(u32, u32)> },
    History { after: Option<(u32, Txid)> },
    Done,
}

#[doc = "Streams one connection's archive rows as the archive records the journal pipeline consumes."]
#[doc = ""]
#[doc = "Order: scope, support, script ownership, then each confirmed transaction with its confirmation"]
#[doc = "in `(height, txid)` order. Memory is bounded by one page."]
pub(crate) struct ChainArchiveRecords<'a> {
    store: &'a SqliteStorage,
    scope: ChainArchiveScope,
    archive_id: String,
    pending: VecDeque<BitcoinArchiveRecord>,
    phase: Phase,
    failed: bool,
}

impl<'a> ChainArchiveRecords<'a> {
    #[doc = "Opens the archive of `scope.connection_id` for offline archive."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the leading support evidence cannot be encoded."]
    pub(crate) fn open(
        store: &'a SqliteStorage,
        scope: ChainArchiveScope,
    ) -> Result<Self, ChainArchiveError> {
        let archive_id = scope.archive_id();
        let snapshot = ArchiveEvidence {
            source: scope.provider.clone(),
            record: format!("chain-archive:{archive_id}:scope"),
        };
        let support = serde_json::to_vec(&serde_json::json!({
            "archive": archive_id,
            "connection_id": scope.connection_id.to_string(),
            "network": scope.network.to_string(),
        }))?;
        let pending = VecDeque::from([
            BitcoinArchiveRecord::Scope(BitcoinArchiveScope {
                snapshot: snapshot.clone(),
                network: scope.network.to_string(),
                sources: vec![ArchiveSourceWallet {
                    source: scope.wallet_feed.clone(),
                    wallet: scope.owned_connection,
                }],
                providers: vec![scope.provider.clone()],
                range_start: None,
                range_end: None,
                transaction_history_complete: scope.coverage == HistoryCoverage::Complete,
            }),
            BitcoinArchiveRecord::Support(SupportInput {
                evidence: snapshot,
                payload: OriginalPayload::new(support, RecordEncoding::Json),
            }),
        ]);
        Ok(Self {
            store,
            scope,
            archive_id,
            pending,
            phase: Phase::Ownership { after: None },
            failed: false,
        })
    }

    fn fill(&mut self) -> Result<(), ChainArchiveError> {
        match &self.phase {
            Phase::Ownership { after } => {
                let page =
                    self.store
                        .watched_scripts_page(self.scope.connection_id, *after, PAGE_ROWS)?;
                let Some(last) = page.last() else {
                    self.phase = Phase::History { after: None };
                    return Ok(());
                };
                let next = Some((last.member, last.index));
                self.pending
                    .extend(ownership_records(&self.scope, &self.archive_id, &page)?);
                self.phase = Phase::Ownership { after: next };
            }
            Phase::History { after } => {
                let page = self.store.chain_history_page(
                    self.scope.connection_id,
                    self.scope.network,
                    *after,
                    PAGE_ROWS,
                )?;
                let Some(last) = page.last() else {
                    self.phase = Phase::Done;
                    return Ok(());
                };
                let next = Some((last.height, last.txid));
                for entry in &page {
                    self.push_transaction(entry)?;
                }
                self.phase = Phase::History { after: next };
            }
            Phase::Done => {}
        }
        Ok(())
    }

    fn push_transaction(&mut self, entry: &HistoryEntry) -> Result<(), ChainArchiveError> {
        let (transaction, confirmation) =
            transaction_records(&self.scope, &self.archive_id, entry)?;
        self.pending.push_back(transaction);
        self.pending.push_back(confirmation);
        Ok(())
    }
}

#[doc = "The transaction and confirmation archive records of one confirmed archive row."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when the row has no stored header or its block time is out of range."]
pub(crate) fn transaction_records(
    scope: &ChainArchiveScope,
    archive_id: &str,
    entry: &HistoryEntry,
) -> Result<(BitcoinArchiveRecord, BitcoinArchiveRecord), ChainArchiveError> {
    let block = entry.block.ok_or(ChainArchiveError::MissingHeader)?;
    let txid = entry.txid.to_string();
    let transaction = BitcoinArchiveRecord::Transaction(TransactionInput {
        evidence: ArchiveEvidence {
            source: scope.wallet_feed.clone(),
            record: format!("chain-archive:{archive_id}:tx:{txid}"),
        },
        txid: txid.clone(),
        acquisition: ArchiveEvidence {
            source: scope.provider.clone(),
            record: format!("chain-archive:{archive_id}:acquire:{txid}"),
        },
        payload: OriginalPayload::new(entry.bytes.clone(), RecordEncoding::BitcoinConsensus),
    });
    let confirmation = BitcoinArchiveRecord::Confirmation(ConfirmationInput {
        txid: txid.clone(),
        block_hash: BlockHash::from_byte_array(block.hash).to_string(),
        height: entry.height,
        timestamp: Timestamp::new(i64::from(block.time), 0)
            .map_err(ChainArchiveError::BlockTime)?,
        evidence: ArchiveEvidence {
            source: scope.provider.clone(),
            record: format!("chain-archive:{archive_id}:confirm:{txid}"),
        },
        payload: confirmation_payload(
            BlockHash::from_byte_array(block.hash),
            entry.height,
            block.time,
        )?,
    });
    Ok((transaction, confirmation))
}

#[doc = "The transaction id text of the transaction record `evidence` names, when this archive wrote it."]
pub(crate) fn row_txid<'a>(
    scope: &ChainArchiveScope,
    archive_id: &str,
    evidence: &'a ArchiveEvidence,
) -> Option<&'a str> {
    if evidence.source != scope.wallet_feed {
        return None;
    }
    evidence
        .record
        .strip_prefix("chain-archive:")?
        .strip_prefix(archive_id)?
        .strip_prefix(":tx:")
}

impl Iterator for ChainArchiveRecords<'_> {
    type Item = Result<BitcoinArchiveRecord, ChainArchiveError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.failed {
                return None;
            }
            if let Some(record) = self.pending.pop_front() {
                return Some(Ok(record));
            }
            if matches!(self.phase, Phase::Done) {
                return None;
            }
            if let Err(error) = self.fill() {
                self.failed = true;
                return Some(Err(error));
            }
        }
    }
}

#[derive(serde::Serialize)]
struct ObservedConfirmation {
    block_hash: String,
    height: u32,
    block_time: u32,
}

pub(crate) fn confirmation_payload(
    block_hash: BlockHash,
    height: u32,
    block_time: u32,
) -> Result<OriginalPayload, ChainArchiveError> {
    Ok(OriginalPayload::new(
        serde_json::to_vec(&ObservedConfirmation {
            block_hash: block_hash.to_string(),
            height,
            block_time,
        })?,
        RecordEncoding::Json,
    ))
}

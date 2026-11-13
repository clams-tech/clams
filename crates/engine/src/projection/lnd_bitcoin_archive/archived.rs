#![doc = "One confirmed LND wallet transaction read from the compact archive."]

use super::{
    ArchiveEvidence, LndWalletArchiveLimits, ProjectionError, child_evidence, invalid,
    ownership_claims, validate_evidence, validate_limits, wallet_row::ArchivedFacts,
};
use crate::cause::because;
use crate::connections::chain_archive::confirmation_payload;
use bitcoin::{BlockHash, hashes::Hash as _};
use clams_bitcoin::archive::{
    ArchiveSpentOutput, BitcoinArchiveRecord, ConfirmationInput, SpentOutputsInput, SupportInput,
    TransactionInput,
};
use clams_source::{OriginalPayload, RecordEncoding, Timestamp};

#[doc = r" One confirmed wallet transaction read from the compact archive."]
pub(crate) struct LndArchivedTransaction<'a> {
    #[doc = r" Source mapped to the caller-authorized logical wallet."]
    pub(crate) wallet_evidence: ArchiveEvidence,
    #[doc = r" Provider evidence naming the archived row."]
    pub(crate) row_evidence: ArchiveEvidence,
    #[doc = r" Transaction identifier the node reported."]
    pub(crate) txid: bitcoin::Txid,
    #[doc = r" Consensus bytes, witness included."]
    pub(crate) raw: &'a [u8],
    #[doc = r" Confirmation height the node reported."]
    pub(crate) height: u32,
    #[doc = r" Whether the node listed this transaction in its own wallet, rather than the"]
    #[doc = r" chain source supplying it because a channel row names it."]
    pub(crate) listed_by_node: bool,
    #[doc = r" Block hash and time in Unix seconds, when the source supplied them."]
    pub(crate) block: Option<([u8; 32], i64)>,
    #[doc = r" Output ownership answers the node gave."]
    pub(crate) ownership: &'a [(u32, bool)],
    #[doc = r" Input ownership answers the node gave."]
    pub(crate) inputs: &'a [(u32, bool)],
    #[doc = r" The outputs the inputs spend, one per non-null input in input order, when all are known."]
    pub(crate) spent: Option<Vec<ArchiveSpentOutput>>,
}

#[doc = r" The records of one archived wallet transaction: its row evidence, bytes, spent outputs,"]
#[doc = r" confirmation and ownership claims."]
#[doc = r" # Errors"]
#[doc = r" Returns invalid retained evidence or a configured native-row/output limit error."]
pub(crate) fn archived_wallet_records(
    transaction: &LndArchivedTransaction<'_>,
    limits: LndWalletArchiveLimits,
) -> Result<Vec<BitcoinArchiveRecord>, ProjectionError> {
    validate_limits(limits)?;
    validate_evidence(&transaction.wallet_evidence)?;
    validate_evidence(&transaction.row_evidence)?;
    if transaction.raw.len() > limits.native.max_transaction_bytes {
        return Err(invalid(
            "LND wallet transaction bytes exceed the configured limit",
        ));
    }
    if transaction.ownership.len() > limits.max_output_claims_per_transaction {
        return Err(invalid(
            "LND wallet output ownership claims exceed the configured limit",
        ));
    }
    let txid = transaction.txid.to_string();
    if transaction.row_evidence.record != format!("lnd-transaction:{txid}") {
        return Err(invalid(
            "LND transaction source identity differs from its id",
        ));
    }
    let mut records = Vec::new();
    let observer = if transaction.listed_by_node {
        records.push(node_row(transaction)?);
        transaction.wallet_evidence.clone()
    } else {
        ArchiveEvidence {
            source: transaction.wallet_evidence.source.clone(),
            record: format!("chain-fill:{txid}"),
        }
    };
    records.push(BitcoinArchiveRecord::Transaction(TransactionInput {
        evidence: observer,
        txid: txid.clone(),
        acquisition: child_evidence(&transaction.row_evidence, "raw-transaction")?,
        payload: OriginalPayload::new(transaction.raw.to_vec(), RecordEncoding::BitcoinConsensus),
    }));
    if let Some(outputs) = &transaction.spent {
        records.push(BitcoinArchiveRecord::SpentOutputs(SpentOutputsInput {
            txid: txid.clone(),
            evidence: child_evidence(&transaction.row_evidence, "spent-outputs")?,
            outputs: outputs.clone(),
            payload: OriginalPayload::new(serde_json::to_vec(outputs)?, RecordEncoding::Json),
        }));
    }
    if let Some((hash, time)) = transaction.block {
        records.push(confirmation(transaction, &txid, (hash, time))?);
    }
    if transaction.listed_by_node {
        records.extend(ownership_claims(
            &transaction.wallet_evidence,
            &transaction.row_evidence,
            &txid,
            transaction.ownership,
        )?);
    }
    Ok(records)
}

fn node_row(
    transaction: &LndArchivedTransaction<'_>,
) -> Result<BitcoinArchiveRecord, ProjectionError> {
    let row = OriginalPayload::new(
        ArchivedFacts {
            raw: transaction.raw,
            height: transaction.height,
            block: transaction.block,
            outputs: transaction.ownership,
            inputs: transaction.inputs,
        }
        .encode()
        .map_err(because(invalid(
            "archived LND wallet transaction is not a transaction",
        )))?,
        RecordEncoding::OpaqueBytes,
    );
    Ok(BitcoinArchiveRecord::Support(SupportInput {
        evidence: transaction.row_evidence.clone(),
        payload: row,
    }))
}

fn confirmation(
    transaction: &LndArchivedTransaction<'_>,
    txid: &str,
    (hash, time): ([u8; 32], i64),
) -> Result<BitcoinArchiveRecord, ProjectionError> {
    let block_hash = BlockHash::from_byte_array(hash);
    let seconds =
        u32::try_from(time).map_err(because(invalid("archived LND block time is out of range")))?;
    Ok(BitcoinArchiveRecord::Confirmation(ConfirmationInput {
        txid: txid.to_owned(),
        block_hash: block_hash.to_string(),
        height: transaction.height,
        timestamp: Timestamp::new(time, 0)
            .map_err(because(invalid("archived LND block time is out of range")))?,
        evidence: child_evidence(&transaction.row_evidence, "confirmation")?,
        payload: confirmation_payload(block_hash, transaction.height, seconds).map_err(because(
            invalid("archived LND confirmation could not be encoded"),
        ))?,
    }))
}

#![doc = r" Adapts retained LND wallet facts to the ordinary Bitcoin archive planner."]
#![doc = r""]
#![doc = r" Consensus inputs supply exact previous outpoints. Parent value and ownership"]
#![doc = r" still come from the corresponding retained parent transaction and output claim."]
#![doc = r" The native LND block fields stay in the retained row and never become chain"]
#![doc = r" confirmations."]
use crate::ProjectionError;
use bitcoin::OutPoint;
use clams_bitcoin::archive::{
    ArchiveEvidence, ArchiveOutPoint, ArchiveOwnershipTarget, ArchivePurpose, ArchivePurposeTarget,
    BitcoinArchiveRecord, OwnershipInput, PurposeInput, SupportInput,
};
use clams_source::{
    OriginalPayload, RecordEncoding,
    transactions::{NativeTransactionKind, NativeTransactionLimits, NativeTransactionRecord},
};
use serde::Serialize;
use std::collections::BTreeSet;

const MAX_EVIDENCE_RECORD_BYTES: usize = 512;

#[doc = r" Uses the same transport-aware decoder for LND native transaction rows in"]
#[doc = r" sync and ordinary Bitcoin archive."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects unsupported encodings, malformed protobuf/JSON and rows whose"]
#[doc = r" transaction identity or metadata disagrees with their exact retained bytes."]
pub(crate) fn decode_lnd_native_transaction(
    payload: &OriginalPayload,
    limits: NativeTransactionLimits,
) -> Result<NativeTransactionRecord, clams_source::transactions::TransactionDecodeError> {
    match payload.encoding {
        RecordEncoding::Json => clams_source::transactions::decode_native_transaction(
            payload,
            NativeTransactionKind::LndGetTransactions,
            limits,
        ),
        RecordEncoding::Protobuf => {
            clams_source::transactions::decode_lnd_grpc_native_transaction(&payload.bytes, limits)
        }
        RecordEncoding::BitcoinConsensus | RecordEncoding::OpaqueBytes | _ => {
            Err(clams_source::transactions::TransactionDecodeError::UnsupportedEncoding)
        }
    }
}

#[doc = r" Per-row limits for converting native transaction and channel observations."]
#[derive(Debug, Clone, Copy)]
pub(crate) struct LndWalletArchiveLimits {
    #[doc = r" Bounds on the exact native row and its decoded consensus transaction."]
    pub native: NativeTransactionLimits,
    #[doc = r" Maximum output ownership assertions emitted for one transaction."]
    pub max_output_claims_per_transaction: usize,
    #[doc = r" Maximum total rows across the open and closed channel snapshots."]
    pub max_channel_rows: usize,
}

#[doc = r" Bounded deduplication state for channel funding outpoints across both snapshots."]
pub(crate) struct LndChannelFundingTracker {
    max_rows: usize,
    rows: usize,
    seen: BTreeSet<OutPoint>,
}

impl LndChannelFundingTracker {
    #[doc = r" Creates the bounded cross-snapshot funding-outpoint set."]
    #[must_use]
    pub(crate) const fn new(max_rows: usize) -> Self {
        Self {
            max_rows,
            rows: 0,
            seen: BTreeSet::new(),
        }
    }
}

fn ownership_claims(
    wallet_evidence: &ArchiveEvidence,
    row_evidence: &ArchiveEvidence,
    txid: &str,
    asserted: &[(u32, bool)],
) -> Result<Vec<BitcoinArchiveRecord>, ProjectionError> {
    let mut records = Vec::with_capacity(asserted.len());
    for (vout, owned) in asserted {
        let claim = OutputOwnershipAssertion {
            assertion: "lnd-get-transactions-is-our-address-v1",
            native_row: row_evidence,
            txid,
            vout: *vout,
            owned: *owned,
        };
        records.push(BitcoinArchiveRecord::Ownership(OwnershipInput {
            evidence: child_evidence(wallet_evidence, &format!("output:{vout}"))?,
            target: ArchiveOwnershipTarget::OutPoint(ArchiveOutPoint {
                txid: txid.to_owned(),
                vout: *vout,
            }),
            owned: *owned,
            payload: OriginalPayload::new(serde_json::to_vec(&claim)?, RecordEncoding::Json),
        }));
    }
    Ok(records)
}

#[doc = r" The records of one exact open/closed channel row: the row itself and a purpose"]
#[doc = r" marking its funding output as specialized so ordinary wallet archive cannot post that"]
#[doc = r" outpoint a second time. Repeated outpoints keep their source rows but yield one purpose."]
#[doc = r" # Errors"]
#[doc = r" Returns invalid evidence or a configured channel-snapshot row limit error."]
pub(crate) fn channel_funding_records(
    tracker: &mut LndChannelFundingTracker,
    outpoint: OutPoint,
    evidence: ArchiveEvidence,
    payload: &OriginalPayload,
    limits: LndWalletArchiveLimits,
) -> Result<Vec<BitcoinArchiveRecord>, ProjectionError> {
    validate_limits(limits)?;
    validate_evidence(&evidence)?;
    validate_payload(payload, limits.native.max_payload_bytes)?;
    if outpoint.is_null() {
        return Err(invalid("LND channel funding outpoint is null"));
    }
    let expected_channel = outpoint.to_string();
    if evidence.record != format!("lnd-open-channel:{expected_channel}")
        && evidence.record != format!("lnd-closed-channel:{expected_channel}")
    {
        return Err(invalid(
            "LND channel source identity differs from funding outpoint",
        ));
    }
    if tracker.max_rows != limits.max_channel_rows {
        return Err(invalid("LND channel funding tracker uses different limits"));
    }
    tracker.rows = tracker
        .rows
        .checked_add(1)
        .ok_or(invalid(CHANNEL_ROWS_EXCEEDED))?;
    if tracker.rows > tracker.max_rows {
        return Err(invalid(CHANNEL_ROWS_EXCEEDED));
    }
    let purpose_evidence = evidence.clone();
    let mut records = vec![BitcoinArchiveRecord::Support(SupportInput {
        evidence,
        payload: payload.clone(),
    })];
    if !tracker.seen.insert(outpoint) {
        return Ok(records);
    }

    let txid = outpoint.txid.to_string();
    let vout = outpoint.vout;
    let claim = ChannelFundingAssertion {
        assertion: "lnd-channel-point-v1",
        channel_row: &purpose_evidence,
        txid: &txid,
        vout,
    };
    let claim_payload = OriginalPayload::new(serde_json::to_vec(&claim)?, RecordEncoding::Json);
    records.push(BitcoinArchiveRecord::Purpose(PurposeInput {
        txid,
        target: ArchivePurposeTarget::Output(vout),
        purpose: ArchivePurpose::ChannelFunding,
        evidence: child_evidence(&purpose_evidence, "channel-funding-purpose")?,
        payload: claim_payload,
    }));
    Ok(records)
}

const CHANNEL_ROWS_EXCEEDED: &str =
    "LND channel snapshot rows exceed the configured limit; raise the channel row limit and resync";

const fn validate_limits(limits: LndWalletArchiveLimits) -> Result<(), ProjectionError> {
    if limits.native.max_payload_bytes == 0
        || limits.native.max_transaction_bytes == 0
        || limits.max_output_claims_per_transaction == 0
        || limits.max_channel_rows == 0
    {
        return Err(invalid("LND wallet archive requires nonzero finite bounds"));
    }
    Ok(())
}

fn validate_payload(payload: &OriginalPayload, maximum: usize) -> Result<(), ProjectionError> {
    if payload.bytes.len() > maximum
        || !matches!(
            payload.encoding,
            RecordEncoding::Json | RecordEncoding::Protobuf
        )
    {
        return Err(invalid(
            "LND wallet source payload is invalid or exceeds its bound",
        ));
    }
    Ok(())
}

fn validate_evidence(evidence: &ArchiveEvidence) -> Result<(), ProjectionError> {
    if evidence.source.is_empty()
        || evidence.source.trim() != evidence.source
        || evidence.source.chars().any(char::is_control)
        || evidence.record.is_empty()
        || evidence.record.trim() != evidence.record
        || evidence.record.chars().any(char::is_control)
        || evidence.record.len() > MAX_EVIDENCE_RECORD_BYTES
    {
        return Err(invalid("LND wallet archive evidence identity is invalid"));
    }
    Ok(())
}

fn child_evidence(
    parent: &ArchiveEvidence,
    suffix: &str,
) -> Result<ArchiveEvidence, ProjectionError> {
    let record = format!("{}:{suffix}", parent.record);
    if record.len() > MAX_EVIDENCE_RECORD_BYTES {
        return Err(invalid("LND wallet evidence identity is too long"));
    }
    Ok(ArchiveEvidence {
        source: parent.source.clone(),
        record,
    })
}

#[derive(Serialize)]
struct OutputOwnershipAssertion<'a> {
    assertion: &'static str,
    native_row: &'a ArchiveEvidence,
    txid: &'a str,
    vout: u32,
    owned: bool,
}

#[derive(Serialize)]
struct ChannelFundingAssertion<'a> {
    assertion: &'static str,
    channel_row: &'a ArchiveEvidence,
    txid: &'a str,
    vout: u32,
}

const fn invalid(message: &'static str) -> ProjectionError {
    ProjectionError::InvalidRequest(message)
}

mod archived;
mod wallet_row;
pub(crate) use archived::{LndArchivedTransaction, archived_wallet_records};
pub(crate) use wallet_row::archived_record;


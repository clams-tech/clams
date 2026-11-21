#![doc = "One Core Lightning node's retained facts about one transaction."]

use std::collections::BTreeSet;

use bitcoin::{OutPoint, Transaction, Txid};
use clams_bitcoin::archive::{
    ArchiveChannelKind, ArchiveEvidence, ArchiveOwnershipTarget, BitcoinArchiveRecord, ChannelInput,
};
use clams_source::{
    funding::{NativeFundingRecord, decode_cln_funding_record},
    movements::{MovementKind, NativeMovementRecord, decode_cln_movement_record},
    routing::{ChannelRecordKind, decode_channel_record},
    transactions::{NativeTransactionKind, NativeTransactionLimits, decode_native_transaction},
};

use crate::{
    projection::process_bitcoin::EvidenceGroup,
    projection::{bitcoin::BitcoinArchiveOptions, process_bitcoin::Source},
};

#[doc = r" One node's retained facts about one transaction, from its own records only."]
pub(super) struct NodeFacts {
    pub(super) evidence: ArchiveEvidence,
    pub(super) transaction: Transaction,
    pub(super) block_height: Option<u32>,
    pub(super) wallet_outputs: BTreeSet<OutPoint>,
    pub(super) chain_moves: Vec<NativeMovementRecord>,
    pub(super) channel_fundings: BTreeSet<OutPoint>,
    pub(super) openings: Vec<Opening>,
    pub(super) delayed_return: Option<OutPoint>,
}

#[doc = r" One channel the node reports opening in this transaction."]
pub(super) struct Opening {
    pub(super) evidence: ArchiveEvidence,
    pub(super) record: NativeFundingRecord,
    #[doc = r" The node has forgotten the channel and reports it only as closed."]
    pub(super) closed: bool,
}

#[doc = r" Collects the node's facts, or `None` when its wallet never reported the transaction."]
pub(super) fn collect(
    group: &EvidenceGroup,
    source: &Source,
    txid: Txid,
    options: &BitcoinArchiveOptions,
) -> Result<Option<NodeFacts>, String> {
    let native = crate::connections::core_ln::native_wallet_source(source.connection_id);
    let max_bytes = options.preparation.processing.max_native_record_bytes;
    let Some((evidence, transaction, block_height)) =
        native_transaction(group, &native, txid, options)?
    else {
        return Ok(None);
    };
    let mut facts = NodeFacts {
        evidence,
        transaction,
        block_height,
        wallet_outputs: BTreeSet::new(),
        chain_moves: Vec::new(),
        channel_fundings: BTreeSet::new(),
        openings: Vec::new(),
        delayed_return: None,
    };
    for record in &group.records {
        match record {
            BitcoinArchiveRecord::Ownership(input) if input.evidence.source == native => {
                if let (true, ArchiveOwnershipTarget::OutPoint(point)) =
                    (input.owned, &input.target)
                {
                    let txid = point
                        .txid
                        .parse::<Txid>()
                        .map_err(|error| format!("CoreLn wallet outpoint is invalid: {error}"))?;
                    facts.wallet_outputs.insert(OutPoint::new(txid, point.vout));
                }
            }
            BitcoinArchiveRecord::ChainMovement(input) if input.evidence.source == native => {
                let decoded =
                    decode_cln_movement_record(&input.payload, MovementKind::Chain, max_bytes)
                        .map_err(|error| format!("CoreLn chain movement is invalid: {error}"))?;
                facts.chain_moves.push(decoded);
            }
            BitcoinArchiveRecord::Channel(input) if input.evidence.source == native => {
                add_channel(&mut facts, input, txid, max_bytes)?;
            }
            BitcoinArchiveRecord::Channel(_)
            | BitcoinArchiveRecord::ChainMovement(_)
            | BitcoinArchiveRecord::Ownership(_)
            | BitcoinArchiveRecord::Scope(_)
            | BitcoinArchiveRecord::NativeTransaction(_)
            | BitcoinArchiveRecord::Transaction(_)
            | BitcoinArchiveRecord::PreviousTransaction(_)
            | BitcoinArchiveRecord::SpentOutputs(_)
            | BitcoinArchiveRecord::Purpose(_)
            | BitcoinArchiveRecord::Confirmation(_)
            | BitcoinArchiveRecord::ChannelCoverage(_)
            | BitcoinArchiveRecord::SpendSet(_)
            | BitcoinArchiveRecord::Support(_)
            | BitcoinArchiveRecord::FundingApplication(_)
            | BitcoinArchiveRecord::ClosingApplication(_) => {}
        }
    }
    let current = facts
        .openings
        .iter()
        .filter(|opening| !opening.closed)
        .map(|opening| opening.record.outpoint())
        .collect::<BTreeSet<_>>();
    let mut closed = BTreeSet::new();
    facts.openings.retain(|opening| {
        !opening.closed
            || (!current.contains(&opening.record.outpoint())
                && closed.insert(opening.record.outpoint()))
    });
    Ok(Some(facts))
}

fn native_transaction(
    group: &EvidenceGroup,
    native: &str,
    txid: Txid,
    options: &BitcoinArchiveOptions,
) -> Result<Option<(ArchiveEvidence, Transaction, Option<u32>)>, String> {
    let limits = NativeTransactionLimits {
        max_payload_bytes: options.preparation.processing.max_native_record_bytes,
        max_transaction_bytes: options
            .preparation
            .processing
            .bitcoin
            .normalization()
            .max_transaction_bytes(),
    };
    let mut selected: Option<(ArchiveEvidence, Transaction, Option<u32>)> = None;
    for record in &group.records {
        let BitcoinArchiveRecord::NativeTransaction(input) = record else {
            continue;
        };
        if input.evidence.source != native {
            continue;
        }
        let decoded = decode_native_transaction(
            &input.payload,
            NativeTransactionKind::ClnListTransactions,
            limits,
        )
        .map_err(|error| format!("CoreLn wallet transaction is invalid: {error}"))?;
        if decoded.transaction().compute_txid() != txid {
            continue;
        }
        let height = decoded
            .observed()
            .block_height
            .map(u32::try_from)
            .transpose()
            .map_err(|error| format!("CoreLn reported height is invalid: {error}"))?;
        let latest = selected
            .as_ref()
            .and_then(|(_, _, previous)| *previous)
            .max(height);
        selected = Some((
            input.evidence.clone(),
            decoded.transaction().clone(),
            latest,
        ));
    }
    Ok(selected)
}

fn add_channel(
    facts: &mut NodeFacts,
    input: &ChannelInput,
    txid: Txid,
    max_bytes: usize,
) -> Result<(), String> {
    let kind = match input.kind {
        ArchiveChannelKind::ClnPeerChannel => ChannelRecordKind::ClnPeerChannel,
        ArchiveChannelKind::ClnClosedChannel => ChannelRecordKind::ClnClosedChannel,
        ArchiveChannelKind::LndOpenChannel | ArchiveChannelKind::LndClosedChannel => {
            return Err("CoreLn source retains an LND channel record".into());
        }
    };
    let decoded = decode_channel_record(&input.payload, kind, max_bytes)
        .map_err(|error| format!("CoreLn channel record is invalid: {error}"))?;
    let funding = decoded.funding_outpoint();
    facts.channel_fundings.insert(funding);
    if let Some(point) = decoded.delayed_return().filter(|point| point.txid == txid) {
        facts.delayed_return = Some(point);
    }
    if funding.txid == txid {
        let record = decode_cln_funding_record(&input.payload, max_bytes)
            .map_err(|error| format!("CoreLn channel funding terms are invalid: {error}"))?;
        facts.openings.push(Opening {
            evidence: input.evidence.clone(),
            record,
            closed: kind == ChannelRecordKind::ClnClosedChannel,
        });
    }
    Ok(())
}

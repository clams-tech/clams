#![doc = "Finds and decodes the retained LND wallet transaction and channel records of an evidence group, and decides wallet binding and other-wallet ownership of a transaction."]

use std::collections::BTreeSet;

use bitcoin::{OutPoint, Transaction, Txid};
use clams_bitcoin::archive::{
    ArchiveEvidence, ArchiveOwnershipTarget, BitcoinArchiveRecord, SupportInput,
};
use clams_bitcoin::{EvidenceRef, SourceId};
use clams_ledger::ConnectionId;
use clams_source::{RecordEncoding, transactions::NativeTransactionRecord};

use crate::{
    projection::lnd_bitcoin_archive::archived_record, projection::process_bitcoin::EvidenceGroup,
};

use super::super::super::LndSource;


pub(in crate::projection::process_bitcoin::node_wallet) fn transaction_support<'a>(
    group: &'a EvidenceGroup,
    lnd: &LndSource,
    txid: &str,
) -> Option<&'a SupportInput> {
    let expected_record = format!("lnd-transaction:{txid}");
    let mut selected = None;
    for record in &group.records {
        let BitcoinArchiveRecord::Support(support) = record else {
            continue;
        };
        if support.evidence.source != lnd.provider_source
            || support.evidence.record != expected_record
        {
            continue;
        }
        selected = Some(support);
    }
    selected
}

pub(in crate::projection::process_bitcoin::node_wallet) fn decode_lnd_transaction(
    support: &SupportInput,
) -> Result<NativeTransactionRecord, String> {
    let decoded = archived_record(&support.payload)
        .map_err(|reason| format!("archived LND wallet transaction is invalid: {reason}"))?;
    Ok(decoded)
}

pub(in crate::projection::process_bitcoin::node_wallet) fn channel_supports<'a>(
    group: &'a EvidenceGroup,
    lnd: &LndSource,
    txid: Txid,
) -> Result<Vec<&'a SupportInput>, String> {
    let mut supports = Vec::new();
    for record in &group.records {
        let BitcoinArchiveRecord::Support(support) = record else {
            continue;
        };
        if support.evidence.source != lnd.provider_source {
            continue;
        }
        if channel_row(support)?.is_some_and(|(_, outpoint)| outpoint.txid == txid) {
            supports.push(support);
        }
    }
    Ok(supports)
}

pub(in crate::projection::process_bitcoin::node_wallet) fn decode_channel(
    support: &SupportInput,
    lnd: &LndSource,
) -> Result<clams_source::funding::NativeFundingRecord, String> {
    let Some((row, outpoint)) = channel_row(support)? else {
        return Err("retained LND channel row identity is invalid".into());
    };
    let max_bytes = lnd.limits.native.max_payload_bytes;
    let decoded = match (row, support.payload.encoding) {
        (ChannelRow::Open, RecordEncoding::Json) => {
            clams_source::funding::decode_lnd_funding_record(&support.payload, max_bytes)
        }
        (ChannelRow::Closed, RecordEncoding::Json) => {
            clams_source::funding::decode_lnd_closed_funding_record(&support.payload, max_bytes)
        }
        (ChannelRow::Open, RecordEncoding::Protobuf) => {
            clams_source::funding::decode_lnd_grpc_funding_record(&support.payload, max_bytes)
        }
        (ChannelRow::Closed, RecordEncoding::Protobuf) => {
            clams_source::funding::decode_lnd_grpc_closed_funding_record(
                &support.payload,
                max_bytes,
            )
        }
        (
            ChannelRow::Open | ChannelRow::Closed,
            RecordEncoding::BitcoinConsensus | RecordEncoding::OpaqueBytes,
        ) => {
            return Err("retained LND channel row has an unsupported encoding".into());
        }
    };
    let decoded =
        decoded.map_err(|error| format!("retained LND channel row is invalid: {error}"))?;
    if outpoint != decoded.outpoint() {
        return Err("LND channel identity differs from decoded funding outpoint".into());
    }
    Ok(decoded)
}

#[doc = r" Which retained LND channel snapshot a support row came from."]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::projection::process_bitcoin::node_wallet) enum ChannelRow {
    #[doc = r" `ListChannels` row."]
    Open,
    #[doc = r" `ClosedChannels` row."]
    Closed,
}

pub(in crate::projection::process_bitcoin::node_wallet) fn channel_row(
    support: &SupportInput,
) -> Result<Option<(ChannelRow, OutPoint)>, String> {
    let record = &support.evidence.record;
    let (row, suffix) = if let Some(suffix) = record.strip_prefix("lnd-open-channel:") {
        (ChannelRow::Open, suffix)
    } else if let Some(suffix) = record.strip_prefix("lnd-closed-channel:") {
        (ChannelRow::Closed, suffix)
    } else {
        return Ok(None);
    };
    let outpoint = suffix
        .parse::<OutPoint>()
        .map_err(|error| format!("retained LND channel row identity is invalid: {error}"))?;
    Ok((suffix == outpoint.to_string()).then_some((row, outpoint)))
}

pub(in crate::projection::process_bitcoin::node_wallet) fn evidence_ref(
    identity: &ArchiveEvidence,
) -> Result<EvidenceRef, String> {
    let source = SourceId::try_new(&identity.source)
        .map_err(|error| format!("invalid retained source id: {error}"))?;
    EvidenceRef::try_new(source, &identity.record)
        .map_err(|error| format!("invalid retained evidence id: {error}"))
}

pub(in crate::projection::process_bitcoin::node_wallet) fn has_wallet_transaction_binding(
    group: &EvidenceGroup,
    txid: Txid,
    wallet_source: &str,
    provider_source: &str,
    native_record: &str,
    node_wallet: ConnectionId,
    raw_transaction: &[u8],
) -> bool {
    group.records.iter().any(|record| {
        let BitcoinArchiveRecord::Transaction(transaction) = record else {
            return false;
        };
        transaction.evidence.source == wallet_source
            && transaction.txid == txid.to_string()
            && transaction.acquisition.source == provider_source
            && transaction.acquisition.record == ::std::format!("{native_record}:raw-transaction")
            && transaction.payload.encoding == RecordEncoding::BitcoinConsensus
            && transaction.payload.bytes == raw_transaction
            && scope_maps_wallet(group, &transaction.evidence.source, node_wallet)
    })
}

fn scope_maps_wallet(group: &EvidenceGroup, source: &str, wallet: ConnectionId) -> bool {
    group.records.iter().any(|record| match record {
        BitcoinArchiveRecord::Scope(scope) => scope
            .sources
            .iter()
            .any(|binding| binding.source == source && binding.wallet == wallet),
        BitcoinArchiveRecord::NativeTransaction(_)
        | BitcoinArchiveRecord::Transaction(_)
        | BitcoinArchiveRecord::PreviousTransaction(_)
        | BitcoinArchiveRecord::SpentOutputs(_)
        | BitcoinArchiveRecord::Ownership(_)
        | BitcoinArchiveRecord::Purpose(_)
        | BitcoinArchiveRecord::Confirmation(_)
        | BitcoinArchiveRecord::Channel(_)
        | BitcoinArchiveRecord::ChannelCoverage(_)
        | BitcoinArchiveRecord::SpendSet(_)
        | BitcoinArchiveRecord::Support(_)
        | BitcoinArchiveRecord::FundingApplication(_)
        | BitcoinArchiveRecord::ClosingApplication(_)
        | BitcoinArchiveRecord::ChainMovement(_) => false,
    })
}

#[doc = r" Whether a wallet other than `node_wallet` claims to own an input or an output of"]
#[doc = r" `transaction`, the evidence that another owned wallet shares its value. Another"]
#[doc = r" wallet observing the transaction or its parents, or owning scripts the transaction"]
#[doc = r" does not touch, leaves the node's own view of it whole."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Rejects a retained parent transaction that is not a consensus transaction."]
pub(in crate::projection::process_bitcoin::node_wallet) fn other_wallet_owns(
    group: &EvidenceGroup,
    node_wallet: ConnectionId,
    transaction: &Transaction,
) -> Result<bool, String> {
    let Some(scope) = group
        .records
        .iter()
        .find_map(crate::projection::bitcoin::records::scope)
    else {
        return Ok(true);
    };
    let txid = transaction.compute_txid();
    let outpoints = transaction
        .input
        .iter()
        .map(|input| input.previous_output)
        .chain(
            (0_u32..)
                .zip(&transaction.output)
                .map(|(vout, _)| OutPoint::new(txid, vout)),
        )
        .map(|outpoint| (outpoint.txid.to_string(), outpoint.vout))
        .collect::<BTreeSet<_>>();
    let mut scripts = transaction
        .output
        .iter()
        .map(|output| output.script_pubkey.to_bytes())
        .collect::<BTreeSet<_>>();
    scripts.extend(spent_scripts(group, transaction)?);
    Ok(group.records.iter().any(|record| {
        let BitcoinArchiveRecord::Ownership(claim) = record else {
            return false;
        };
        let relevant = match &claim.target {
            ArchiveOwnershipTarget::OutPoint(value) => {
                outpoints.contains(&(value.txid.to_ascii_lowercase(), value.vout))
            }
            ArchiveOwnershipTarget::Script(script) => scripts.contains(script),
        };
        claim.owned
            && relevant
            && scope
                .sources
                .iter()
                .find(|source| source.source == claim.evidence.source)
                .is_none_or(|source| source.wallet != node_wallet)
    }))
}

#[doc = r" The scripts of the outputs `transaction` spends that the group retains, from its"]
#[doc = r" parent transactions and the spent outputs a source reported."]
fn spent_scripts(group: &EvidenceGroup, transaction: &Transaction) -> Result<Vec<Vec<u8>>, String> {
    let spent = transaction
        .input
        .iter()
        .map(|input| input.previous_output)
        .collect::<BTreeSet<_>>();
    let mut scripts = Vec::new();
    for record in &group.records {
        let parent = match record {
            BitcoinArchiveRecord::PreviousTransaction(value) => &value.transaction,
            BitcoinArchiveRecord::Transaction(value) => &value.payload.bytes,
            BitcoinArchiveRecord::SpentOutputs(value) => {
                scripts.extend(
                    value
                        .outputs
                        .iter()
                        .map(|output| output.script_pubkey.clone()),
                );
                continue;
            }
            BitcoinArchiveRecord::Scope(_)
            | BitcoinArchiveRecord::NativeTransaction(_)
            | BitcoinArchiveRecord::Ownership(_)
            | BitcoinArchiveRecord::Purpose(_)
            | BitcoinArchiveRecord::Confirmation(_)
            | BitcoinArchiveRecord::Channel(_)
            | BitcoinArchiveRecord::ChannelCoverage(_)
            | BitcoinArchiveRecord::SpendSet(_)
            | BitcoinArchiveRecord::Support(_)
            | BitcoinArchiveRecord::FundingApplication(_)
            | BitcoinArchiveRecord::ClosingApplication(_)
            | BitcoinArchiveRecord::ChainMovement(_) => continue,
        };
        let parent = bitcoin::consensus::deserialize::<Transaction>(parent)
            .map_err(|error| format!("retained transaction is invalid: {error}"))?;
        let parent_txid = parent.compute_txid();
        scripts.extend(
            (0_u32..)
                .zip(parent.output)
                .filter(|(vout, _)| spent.contains(&OutPoint::new(parent_txid, *vout)))
                .map(|(_, output)| output.script_pubkey.into_bytes()),
        );
    }
    Ok(scripts)
}

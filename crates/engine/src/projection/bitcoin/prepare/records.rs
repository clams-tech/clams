#![doc = "Decodes a transaction's current and previous observations and its channel evidence from the Bitcoin archive records of one evidence group."]

use super::{BitcoinArchiveOptions, claims, display, evidence};
use bitcoin::Txid;
use clams_bitcoin::EvidenceRef;
use clams_bitcoin::archive::{ArchiveChannelKind, ArchiveTransactionKind, BitcoinArchiveRecord};
use clams_core::{
    bitcoin::processing::BitcoinProcessingScope,
    transaction::{ChannelIndexCoverage, PreparedChannelEvidence, TransactionObservationAudit},
};
use clams_source::{
    routing::ChannelRecordKind,
    transactions::{NativeTransactionKind, NativeTransactionLimits, decode_native_transaction},
};
use std::collections::BTreeMap;

pub(super) struct TransactionObservations {
    pub(super) current: Vec<TransactionObservationAudit>,
    pub(super) previous: Vec<TransactionObservationAudit>,
    pub(super) native_withdrawal_inputs: std::collections::BTreeSet<bitcoin::OutPoint>,
}

#[doc = " A retained wallet withdrawal row selects one exact input. This only makes"]
#[doc = " that input eligible for snapshot-local completeness; the sealed index"]
#[doc = " supplies the exhaustive retained candidate set."]
pub(super) fn transactions(
    records: &[BitcoinArchiveRecord],
    txid: Txid,
    options: &BitcoinArchiveOptions,
) -> Result<TransactionObservations, String> {
    let mut observations = Vec::new();
    let mut previous = Vec::new();
    let mut native_wallet_withdrawal_inputs = std::collections::BTreeSet::new();
    let limits = options.preparation.processing;
    let mut total = 0usize;
    let purpose_counts = purpose_counts(records)?;
    let mut total_purposes = 0usize;
    let mut movements = claims::ChainMovements::default();

    for record in records {
        let Some((transaction, observed, parent_only)) = decode_transaction(record, options)?
        else {
            continue;
        };
        total = total
            .checked_add(transaction.total_size())
            .ok_or("transaction byte count overflow")?;
        if total > limits.max_transaction_bytes {
            return Err("aggregate transaction bytes exceed preparation bound".into());
        }
        let named = transaction.compute_txid();
        let (count, maximum) = if named == txid && !parent_only {
            (observations.len(), limits.bitcoin.max_observations())
        } else {
            (previous.len(), options.preparation.inventory.max_records())
        };
        if count >= maximum {
            return Err("transaction observation count exceeds preparation bound".into());
        }
        total_purposes = total_purposes
            .checked_add(purpose_counts.get(&named).copied().unwrap_or(0))
            .ok_or("purpose count overflow")?;
        if total_purposes > limits.bitcoin.max_purpose_claims() {
            return Err("expanded purpose claims exceed preparation bound".into());
        }

        let purpose_claims = claims::purposes(records, &mut movements, named)?;
        let confirmation = claims::confirmation(records, named)?;
        if named == txid && confirmation.is_some() {
            native_wallet_withdrawal_inputs.extend(purpose_claims.complete_spends);
        }
        let audit = TransactionObservationAudit {
            transaction,
            observed,
            confirmation,
            input_purposes: purpose_claims.inputs,
            output_purposes: purpose_claims.outputs,
        };
        if named == txid && !parent_only {
            observations.push(audit);
        } else {
            previous.push(audit);
        }
    }
    previous.retain(|parent| parent.transaction.compute_txid() != txid);
    Ok(TransactionObservations {
        current: observations,
        previous,
        native_withdrawal_inputs: native_wallet_withdrawal_inputs,
    })
}

fn decode_transaction(
    record: &BitcoinArchiveRecord,
    options: &BitcoinArchiveOptions,
) -> Result<Option<(bitcoin::Transaction, EvidenceRef, bool)>, String> {
    let limits = options.preparation.processing;
    match record {
        BitcoinArchiveRecord::NativeTransaction(value) => {
            let kind = match value.kind {
                ArchiveTransactionKind::ClnListTransactions => {
                    NativeTransactionKind::ClnListTransactions
                }
                ArchiveTransactionKind::LndGetTransactions => {
                    NativeTransactionKind::LndGetTransactions
                }
            };
            let decoded = decode_native_transaction(
                &value.payload,
                kind,
                NativeTransactionLimits {
                    max_payload_bytes: limits.max_native_record_bytes,
                    max_transaction_bytes: limits.bitcoin.normalization().max_transaction_bytes(),
                },
            )
            .map_err(display)?;
            Ok(Some((
                decoded.transaction().clone(),
                evidence(&value.evidence)?,
                false,
            )))
        }
        BitcoinArchiveRecord::Transaction(value) => Ok(Some((
            neutral_transaction(
                value,
                limits.bitcoin.normalization().max_transaction_bytes(),
            )?,
            evidence(&value.evidence)?,
            false,
        ))),
        BitcoinArchiveRecord::PreviousTransaction(value) => {
            if value.transaction.len() > options.preparation.inventory.max_transaction_bytes() {
                return Err("previous transaction exceeds byte bound".into());
            }
            Ok(Some((
                bitcoin::consensus::deserialize(&value.transaction).map_err(display)?,
                evidence(&value.evidence)?,
                true,
            )))
        }
        BitcoinArchiveRecord::Scope(_)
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
        | BitcoinArchiveRecord::ChainMovement(_) => Ok(None),
    }
}

fn purpose_counts(records: &[BitcoinArchiveRecord]) -> Result<BTreeMap<Txid, usize>, String> {
    let mut counts = BTreeMap::<Txid, usize>::new();
    for record in records {
        if let BitcoinArchiveRecord::Purpose(value) = record {
            let named = value.txid.parse().map_err(display)?;
            let count = counts.entry(named).or_default();
            *count = count.saturating_add(1);
        }
    }
    Ok(counts)
}

const fn channel_record_kind(kind: ArchiveChannelKind) -> ChannelRecordKind {
    match kind {
        ArchiveChannelKind::ClnPeerChannel => ChannelRecordKind::ClnPeerChannel,
        ArchiveChannelKind::ClnClosedChannel => ChannelRecordKind::ClnClosedChannel,
        ArchiveChannelKind::LndOpenChannel => ChannelRecordKind::LndOpenChannel,
        ArchiveChannelKind::LndClosedChannel => ChannelRecordKind::LndClosedChannel,
    }
}

#[doc = " Whether `source` is a Lightning node wallet whose own channel coverage the scope"]
#[doc = " requires: a Core Lightning or LND wallet feed."]
fn is_channel_capable(source: &str) -> bool {
    crate::connections::core_ln::is_native_wallet_source(source)
        || crate::connections::lnd::is_wallet_source(source)
}

#[doc = " Wallet scan coverage shares this portable record variant but does not assert"]
#[doc = " Lightning channel enumeration for a scope holding a node wallet."]
pub(super) fn channels(
    records: &[BitcoinArchiveRecord],
    scope: &BitcoinProcessingScope,
) -> Result<(Vec<PreparedChannelEvidence>, ChannelIndexCoverage), String> {
    let mut channels = Vec::new();
    let required_coverage = scope
        .sources()
        .sources()
        .iter()
        .filter(|source| is_channel_capable(source.source().as_str()))
        .map(|source| source.source().as_str().to_owned())
        .collect::<std::collections::BTreeSet<_>>();
    let mut coverage = BTreeMap::new();
    for record in records {
        match record {
            BitcoinArchiveRecord::Channel(value) => channels.push(PreparedChannelEvidence {
                network: scope.network(),
                observed: evidence(&value.evidence)?,
                payload: value.payload.clone(),
                kind: channel_record_kind(value.kind),
            }),
            BitcoinArchiveRecord::ChannelCoverage(value) => {
                let is_node = is_channel_capable(&value.evidence.source);
                if !required_coverage.is_empty() && !is_node {
                    continue;
                }
                if is_node && !required_coverage.contains(&value.evidence.source) {
                    return Err("channel coverage assertion has no channel-capable source".into());
                }
                coverage.insert(value.evidence.source.clone(), value);
            }
            BitcoinArchiveRecord::Scope(_)
            | BitcoinArchiveRecord::NativeTransaction(_)
            | BitcoinArchiveRecord::Transaction(_)
            | BitcoinArchiveRecord::PreviousTransaction(_)
            | BitcoinArchiveRecord::SpentOutputs(_)
            | BitcoinArchiveRecord::Ownership(_)
            | BitcoinArchiveRecord::Purpose(_)
            | BitcoinArchiveRecord::Confirmation(_)
            | BitcoinArchiveRecord::SpendSet(_)
            | BitcoinArchiveRecord::Support(_)
            | BitcoinArchiveRecord::FundingApplication(_)
            | BitcoinArchiveRecord::ClosingApplication(_)
            | BitcoinArchiveRecord::ChainMovement(_) => {}
        }
    }
    let complete = if required_coverage.is_empty() {
        !coverage.is_empty() && coverage.values().all(|assertion| assertion.complete)
    } else {
        required_coverage.iter().all(|source| {
            coverage
                .get(source)
                .is_some_and(|assertion| assertion.complete)
        })
    };
    let evidence = if complete {
        scope.snapshot().clone()
    } else if let Some(assertion) = coverage.values().find(|value| !value.complete) {
        evidence(&assertion.evidence)?
    } else {
        scope.snapshot().clone()
    };
    let channel_index = if complete {
        ChannelIndexCoverage::Complete {
            scope: scope.clone(),
            evidence,
        }
    } else {
        ChannelIndexCoverage::Incomplete {
            scope: scope.clone(),
            evidence,
        }
    };
    Ok((channels, channel_index))
}

fn neutral_transaction(
    value: &clams_bitcoin::archive::TransactionInput,
    maximum_bytes: usize,
) -> Result<bitcoin::Transaction, String> {
    if value.payload.bytes.len() > maximum_bytes
        || value.payload.encoding != clams_source::RecordEncoding::BitcoinConsensus
    {
        return Err("transaction encoding mismatch or byte bound exceeded".into());
    }
    let transaction: bitcoin::Transaction =
        bitcoin::consensus::deserialize(&value.payload.bytes).map_err(display)?;
    Ok(transaction)
}

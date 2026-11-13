#![doc = "Purpose and movement ownership claims in Bitcoin archive preparation."]

mod movement_ownership;

pub(super) use movement_ownership::ChainMovements;

use super::{display, evidence, outpoint, timestamp};
use crate::projection::process_bitcoin::EvidenceGroup;
use bitcoin::{Network, Txid};
use clams_bitcoin::archive::{
    ArchiveOwnershipTarget, ArchivePurpose, ArchivePurposeTarget, BitcoinArchiveRecord,
};
use clams_bitcoin::{ChainConfirmation, OwnershipAssertion, OwnershipClaim, OwnershipTarget};
use clams_core::bitcoin::{
    InputPurposeClaim, OutputPurposeClaim,
    processing::{
        BitcoinProcessingScope, BitcoinSpendEvidence, InputSpendSet, SpendCandidate,
        SpendSetCompleteness,
    },
};
use clams_journal::bitcoin::{InputPurpose, OutputPurpose, SpecializedPurpose};

pub(super) struct PurposeClaims {
    pub(super) inputs: Vec<InputPurposeClaim>,
    pub(super) outputs: Vec<OutputPurposeClaim>,
    pub(super) complete_spends: std::collections::BTreeSet<bitcoin::OutPoint>,
}

pub(super) fn ownership(
    records: &[BitcoinArchiveRecord],
    network: Network,
    observations: &[clams_core::transaction::TransactionObservationAudit],
    previous: &[clams_core::transaction::TransactionObservationAudit],
    spent: &[clams_bitcoin::SpentOutputRecord],
) -> Result<Vec<OwnershipClaim>, String> {
    let transactions = movement_ownership::Transactions::new(observations, previous, spent);
    let mut claims = records
        .iter()
        .filter_map(|record| match record {
            BitcoinArchiveRecord::Ownership(value)
                if !(crate::connections::core_ln::is_native_wallet_source(
                    &value.evidence.source,
                ) && value.evidence.record.starts_with("output:")) =>
            {
                Some(value)
            }
            BitcoinArchiveRecord::Scope(_)
            | BitcoinArchiveRecord::NativeTransaction(_)
            | BitcoinArchiveRecord::Transaction(_)
            | BitcoinArchiveRecord::PreviousTransaction(_)
            | BitcoinArchiveRecord::SpentOutputs(_)
            | BitcoinArchiveRecord::Purpose(_)
            | BitcoinArchiveRecord::Confirmation(_)
            | BitcoinArchiveRecord::Channel(_)
            | BitcoinArchiveRecord::ChannelCoverage(_)
            | BitcoinArchiveRecord::SpendSet(_)
            | BitcoinArchiveRecord::Support(_)
            | BitcoinArchiveRecord::FundingApplication(_)
            | BitcoinArchiveRecord::ClosingApplication(_)
            | BitcoinArchiveRecord::ChainMovement(_)
            | BitcoinArchiveRecord::Ownership(_) => None,
        })
        .map(|value| {
            Ok(OwnershipClaim::new(
                network,
                match &value.target {
                    ArchiveOwnershipTarget::OutPoint(value) => {
                        OwnershipTarget::OutPoint(outpoint(value)?)
                    }
                    ArchiveOwnershipTarget::Script(bytes) => {
                        OwnershipTarget::Script(bitcoin::ScriptBuf::from_bytes(bytes.clone()))
                    }
                },
                evidence(&value.evidence)?,
                if value.owned {
                    OwnershipAssertion::Owned
                } else {
                    OwnershipAssertion::NotOwned
                },
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    claims.extend(movement_ownership::fund_claims(
        records,
        network,
        &transactions,
    )?);
    claims.extend(movement_ownership::claims(records, network, &transactions)?);
    Ok(claims)
}

pub(super) fn purposes<'a>(
    records: &'a [BitcoinArchiveRecord],
    movements: &mut ChainMovements<'a>,
    txid: Txid,
) -> Result<PurposeClaims, String> {
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    for record in records {
        let BitcoinArchiveRecord::Purpose(value) = record else {
            continue;
        };
        let named: Txid = value.txid.parse().map_err(display)?;
        if named != txid {
            continue;
        }
        match &value.target {
            ArchivePurposeTarget::Input(target) => {
                let purpose = input_purpose(value.purpose)?;
                inputs.push(InputPurposeClaim::new(
                    outpoint(target)?,
                    purpose,
                    evidence(&value.evidence)?,
                ));
            }
            ArchivePurposeTarget::Output(vout) => {
                let purpose = output_purpose(value.purpose)?;
                outputs.push(OutputPurposeClaim::new(
                    *vout,
                    purpose,
                    evidence(&value.evidence)?,
                ));
            }
        }
    }
    let native = movement_ownership::purposes(records, movements, txid)?;
    inputs.extend(native.inputs);
    outputs.extend(native.outputs);
    Ok(PurposeClaims {
        inputs,
        outputs,
        complete_spends: native.complete_spends,
    })
}

const fn specialized_purpose(purpose: ArchivePurpose) -> Option<SpecializedPurpose> {
    match purpose {
        ArchivePurpose::ChannelFunding => Some(SpecializedPurpose::ChannelFunding),
        ArchivePurpose::ChannelClaim => Some(SpecializedPurpose::ChannelClaim),
        ArchivePurpose::ChannelHtlc => Some(SpecializedPurpose::ChannelHtlc),
        ArchivePurpose::ChannelAnchor => Some(SpecializedPurpose::ChannelAnchor),
        ArchivePurpose::Ordinary | ArchivePurpose::Unknown | ArchivePurpose::Burn => None,
    }
}

fn input_purpose(purpose: ArchivePurpose) -> Result<InputPurpose, String> {
    match (purpose, specialized_purpose(purpose)) {
        (_, Some(specialized)) => Ok(InputPurpose::Specialized(specialized)),
        (ArchivePurpose::Ordinary, None) => Ok(InputPurpose::Ordinary),
        (ArchivePurpose::Unknown, None) => Ok(InputPurpose::Unknown),
        _ => Err("invalid input purpose".into()),
    }
}

fn output_purpose(purpose: ArchivePurpose) -> Result<OutputPurpose, String> {
    match (purpose, specialized_purpose(purpose)) {
        (_, Some(specialized)) => Ok(OutputPurpose::Specialized(specialized)),
        (ArchivePurpose::Ordinary, None) => Ok(OutputPurpose::Ordinary),
        (ArchivePurpose::Unknown, None) => Ok(OutputPurpose::Unknown),
        (ArchivePurpose::Burn, None) => Ok(OutputPurpose::Burn),
        _ => Err("invalid output purpose".into()),
    }
}

pub(super) fn confirmation(
    records: &[BitcoinArchiveRecord],
    txid: Txid,
) -> Result<Option<ChainConfirmation>, String> {
    let mut result = None;
    for record in records {
        let BitcoinArchiveRecord::Confirmation(value) = record else {
            continue;
        };
        let named: Txid = value.txid.parse().map_err(display)?;
        if named != txid {
            continue;
        }
        let next = ChainConfirmation::new(
            value.block_hash.parse().map_err(display)?,
            value.height,
            timestamp(value.timestamp)?,
        );
        if result.is_some_and(|previous| previous != next) {
            return Err("conflicting active-chain confirmations".into());
        }
        result = Some(next);
    }
    Ok(result)
}

#[doc = " Eligibility selects an exact input; completeness comes from the sealed"]
#[doc = " index's exhaustive candidate join for this snapshot."]
pub(super) fn spends(
    group: &EvidenceGroup,
    scope: &BitcoinProcessingScope,
    observed_complete: bool,
    eligible_inputs: &std::collections::BTreeSet<bitcoin::OutPoint>,
) -> Result<BitcoinSpendEvidence, String> {
    let mut indexed = std::collections::BTreeMap::<
        bitcoin::OutPoint,
        std::collections::BTreeSet<SpendCandidate>,
    >::new();
    for candidate in &group.spend_candidates {
        indexed
            .entry(outpoint(&candidate.outpoint)?)
            .or_default()
            .insert(SpendCandidate::new(
                candidate.txid.parse().map_err(display)?,
                evidence(&candidate.evidence)?,
            ));
    }
    let mut sets = Vec::new();
    let mut covered = std::collections::BTreeSet::new();
    for record in &group.records {
        let BitcoinArchiveRecord::SpendSet(value) = record else {
            continue;
        };
        let target = outpoint(&value.outpoint)?;
        if !covered.insert(target) {
            return Err("duplicate spend set for the same output".into());
        }
        let actual = indexed.get(&target);
        for candidate in &value.candidates {
            let candidate = SpendCandidate::new(
                candidate.txid.parse().map_err(display)?,
                evidence(&candidate.evidence)?,
            );
            if !actual.is_some_and(|actual| actual.contains(&candidate)) {
                return Err("spend candidate lacks matching retained transaction input".into());
            }
        }
        let candidates = actual
            .into_iter()
            .flat_map(|actual| actual.iter().cloned())
            .collect();
        sets.push(InputSpendSet::new(
            target,
            if value.complete {
                SpendSetCompleteness::Complete
            } else {
                SpendSetCompleteness::Unknown
            },
            candidates,
        ));
    }
    for (target, candidates) in indexed {
        if !covered.contains(&target) {
            sets.push(InputSpendSet::new(
                target,
                if observed_complete || eligible_inputs.contains(&target) {
                    SpendSetCompleteness::Complete
                } else {
                    SpendSetCompleteness::Unknown
                },
                candidates.into_iter().collect(),
            ));
        }
    }
    Ok(BitcoinSpendEvidence::new(
        scope.snapshot().clone(),
        scope.network(),
        sets,
    ))
}

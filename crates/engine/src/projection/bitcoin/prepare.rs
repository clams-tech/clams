#![doc = "Prepares Bitcoin archive evidence groups for accounting."]

use super::BitcoinArchiveOptions;
use crate::projection::process_bitcoin::EvidenceGroup;
use bitcoin::{Network, Txid};
use clams_bitcoin::archive::{ArchiveEvidence, ArchiveOutPoint, BitcoinArchiveRecord};
use clams_bitcoin::{EvidenceRef, SourceId, SourceWallet, WalletSources};
use clams_core::{
    bitcoin::processing::BitcoinProcessingScope,
    transaction::{PreparedTransactionEvidence, TransactionDisposition, prepare_transaction},
};
use clams_journal::rules::AccountRules;
use clams_ledger::TimeRange;
use clams_source::Timestamp;
mod active;
mod claims;
pub(super) mod closing;
pub(super) mod funding;
mod records;
mod rules;
mod spent;

pub(super) fn process_group(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
    rules: &AccountRules,
) -> Result<(TransactionDisposition, Option<String>), String> {
    let input = prepare_group(group, txid, options)?;
    let recipient = primary_external_recipient(&input);
    let disposition =
        prepare_transaction(&input, options.asset, rules, options.preparation).map_err(display)?;
    Ok((disposition, recipient))
}

fn primary_external_recipient(input: &PreparedTransactionEvidence) -> Option<String> {
    let tx = &input.observations.first()?.transaction;
    let mut owned_outpoints = std::collections::BTreeSet::new();
    let mut owned_scripts = std::collections::BTreeSet::new();
    for claim in &input.ownership {
        if claim.assertion() != clams_bitcoin::OwnershipAssertion::Owned {
            continue;
        }
        match claim.target() {
            clams_bitcoin::OwnershipTarget::OutPoint(op) => {
                owned_outpoints.insert(*op);
            }
            clams_bitcoin::OwnershipTarget::Script(script) => {
                owned_scripts.insert(script.clone());
            }
        }
    }
    let network = input.scope.network();
    for (index, output) in tx.output.iter().enumerate() {
        let Ok(vout) = u32::try_from(index) else {
            break;
        };
        if output.script_pubkey.is_op_return() {
            continue;
        }
        let op = bitcoin::OutPoint::new(input.txid, vout);
        if owned_outpoints.contains(&op) || owned_scripts.contains(&output.script_pubkey) {
            continue;
        }
        match bitcoin::Address::from_script(&output.script_pubkey, network) {
            Ok(address) => return Some(address.to_string()),
            Err(error) => {
                tracing::trace!(%error, "skipping non-addressable Bitcoin output script");
            }
        }
    }
    None
}

pub(crate) fn prepare_group(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
) -> Result<PreparedTransactionEvidence, String> {
    prepare_evidence(group, txid, options, false)
}

pub(crate) fn prepare_evidence(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
    lifecycle: bool,
) -> Result<PreparedTransactionEvidence, String> {
    prepare_evidence_inner(group, txid, options, lifecycle, None)
}

fn prepare_evidence_inner(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
    lifecycle: bool,
    captured_input_target: Option<Txid>,
) -> Result<PreparedTransactionEvidence, String> {
    let scopes = group
        .records
        .iter()
        .filter_map(crate::projection::bitcoin::records::scope)
        .collect::<Vec<_>>();
    let [scope] = scopes.as_slice() else {
        return Err("expected exactly one retained scope".into());
    };
    let network: Network = scope.network.parse().map_err(display)?;
    let sources = wallet_sources(scope, options)?;
    let snapshot = evidence(&scope.snapshot)?;
    let providers = &scope.providers;
    if providers.len() > options.preparation.ownership.max_sources() {
        return Err("provider count exceeds preparation bound".into());
    }
    let scope = BitcoinProcessingScope::new(
        snapshot.clone(),
        network,
        sources,
        TimeRange::try_new(
            scope.range_start.map(timestamp).transpose()?,
            scope.range_end.map(timestamp).transpose()?,
        )
        .map_err(display)?,
    );
    if !lifecycle && targets_lifecycle_application(&group.records, txid) {
        return Err("lifecycle application requires its specialized preparation".into());
    }
    let txid: Txid = txid.parse().map_err(display)?;
    let records::TransactionObservations {
        current: observations,
        previous,
        native_withdrawal_inputs,
    } = records::transactions(&group.records, txid, options)?;
    let spent = spent::spent_outputs(&group.records, &observations, &previous)?;
    let ownership = claims::ownership(&group.records, network, &observations, &previous, &spent)?;
    let mut eligible_inputs = native_withdrawal_inputs;
    if let Some(target) = captured_input_target {
        if target != txid {
            return Err("captured input target differs from prepared transaction".into());
        }
        eligible_inputs.extend(confirmed_input_outpoints(&observations, target));
    }
    let spends = claims::spends(
        group,
        &scope,
        options.preparation.observed_spends_complete,
        &eligible_inputs,
    )?;
    let (channels, channel_index) = records::channels(&group.records, &scope)?;
    Ok(PreparedTransactionEvidence {
        allocation: options.allocation.clone(),
        scope,
        txid,
        observations,
        previous,
        spent,
        ownership,
        spends,
        channels,
        channel_index,
        archive: snapshot,
    })
}

fn wallet_sources(
    scope: &clams_bitcoin::archive::BitcoinArchiveScope,
    options: &BitcoinArchiveOptions,
) -> Result<WalletSources, String> {
    if scope.sources.len() > options.preparation.ownership.max_sources() {
        return Err("source mapping count exceeds preparation bound".into());
    }
    let sources = scope
        .sources
        .iter()
        .map(|source| {
            Ok(SourceWallet::new(
                SourceId::try_new(&source.source).map_err(display)?,
                source.wallet,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    WalletSources::try_new(sources, options.preparation.ownership).map_err(display)
}

fn targets_lifecycle_application(records: &[BitcoinArchiveRecord], txid: &str) -> bool {
    records.iter().any(|record| {
        let target = match record {
            BitcoinArchiveRecord::FundingApplication(value) => &value.txid,
            BitcoinArchiveRecord::ClosingApplication(value) => &value.txid,
            BitcoinArchiveRecord::Scope(_)
            | BitcoinArchiveRecord::NativeTransaction(_)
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
            | BitcoinArchiveRecord::ChainMovement(_) => return false,
        };
        crate::projection::bitcoin::records::targets_txid(target, txid)
    })
}

fn confirmed_input_outpoints(
    observations: &[clams_core::transaction::TransactionObservationAudit],
    target: Txid,
) -> std::collections::BTreeSet<bitcoin::OutPoint> {
    let mut matching = observations
        .iter()
        .filter(|observation| observation.transaction.compute_txid() == target);
    let Some(first) = matching.next() else {
        return std::collections::BTreeSet::new();
    };
    let Some(confirmation) = first.confirmation else {
        return std::collections::BTreeSet::new();
    };
    let outpoints = first
        .transaction
        .input
        .iter()
        .map(|input| input.previous_output)
        .collect::<std::collections::BTreeSet<_>>();
    if matching.any(|observation| {
        observation.confirmation != Some(confirmation)
            || observation
                .transaction
                .input
                .iter()
                .map(|input| input.previous_output)
                .collect::<std::collections::BTreeSet<_>>()
                != outpoints
            || observation.transaction.input.len() != outpoints.len()
    }) {
        return std::collections::BTreeSet::new();
    }
    if outpoints.is_empty()
        || outpoints.len() != first.transaction.input.len()
        || outpoints.iter().any(bitcoin::OutPoint::is_null)
    {
        return std::collections::BTreeSet::new();
    }
    outpoints
}

pub(crate) use rules::{prepare_closing_rules, prepare_funding_rules, prepare_rules};

pub(super) const fn party_scope(
    input: &clams_bitcoin::archive::FundingPartyScopeInput,
) -> clams_journal::channel::ChannelParty {
    match input {
        clams_bitcoin::archive::FundingPartyScopeInput::Owned {
            lightning_wallet,
            onchain_wallet,
        } => clams_journal::channel::ChannelParty::Owned {
            lightning_wallet: *lightning_wallet,
            onchain_wallet: *onchain_wallet,
        },
        clams_bitcoin::archive::FundingPartyScopeInput::External => {
            clams_journal::channel::ChannelParty::External
        }
        clams_bitcoin::archive::FundingPartyScopeInput::Unknown => {
            clams_journal::channel::ChannelParty::Unknown
        }
    }
}

fn evidence(value: &ArchiveEvidence) -> Result<EvidenceRef, String> {
    EvidenceRef::try_new(
        SourceId::try_new(&value.source).map_err(display)?,
        &value.record,
    )
    .map_err(display)
}
fn outpoint(value: &ArchiveOutPoint) -> Result<bitcoin::OutPoint, String> {
    Ok(bitcoin::OutPoint::new(
        value.txid.parse().map_err(display)?,
        value.vout,
    ))
}
fn timestamp(value: Timestamp) -> Result<clams_ledger::Timestamp, String> {
    clams_ledger::Timestamp::from_timestamp(value.seconds(), value.nanoseconds())
        .ok_or_else(|| "timestamp outside supported range".into())
}
fn display(error: impl std::fmt::Display) -> String {
    error.to_string()
}


#![doc = r" Preparation of one Bitcoin network from all retained owners."]

use crate::projection::PushJournal;
use clams_bitcoin::archive::BitcoinArchiveRecord;
use clams_source::transactions::{
    NativeTransactionKind, NativeTransactionLimits, decode_native_transaction_identity,
};

use super::{
    ArchiveEvidence, BitcoinArchiveOptions, BitcoinArchiveScope, CancellationToken, Engine,
    JOURNAL_PROCESS_SNAPSHOT_SOURCE, Prepared, ProjectionError, Source, issues::Issues,
};

pub(super) struct Inputs<'a> {
    pub engine: &'a Engine,
    pub network: &'a str,
    pub group: &'a [Source],
    pub sorter: &'a mut PushJournal<'a>,
    pub cancellation: &'a CancellationToken,
    #[doc = r" The units an incremental build redoes; `None` plans the whole network."]
    pub dirty: Option<&'a mut super::super::dirty::Dirty>,
}

pub(super) fn run(input: Inputs<'_>, prepared: &mut Prepared) -> Result<(), ProjectionError> {
    if input.cancellation.is_cancelled() {
        return Err(ProjectionError::Cancelled { artifact: None });
    }
    if let Some(dirty) = input.dirty.as_deref()
        && !dirty.units.networks.contains(input.network)
        && !dirty.node_networks.contains(input.network)
        && !dirty
            .units
            .units
            .iter()
            .any(|(kind, _)| *kind == clams_storage_sqlite::UNIT_KIND_BITCOIN_TX)
    {
        return Ok(());
    }
    let read = input
        .engine
        .read()
        .map_err(ProjectionError::SourceStorage)?;
    let asset = crate::connections::bitcoin_asset::registered_native_bitcoin_asset(
        &read,
        ProjectionError::SourceStorage,
    )?;
    let archived = super::node_wallet::ArchivedCloses::load(input.engine, input.group)?;
    drop(read);
    super::units::run(input, prepared, asset, &archived)
}

pub(super) fn archive_scope(network: &str, group: &[Source]) -> (BitcoinArchiveScope, usize) {
    let mut combined = BitcoinArchiveScope {
        snapshot: ArchiveEvidence {
            source: JOURNAL_PROCESS_SNAPSHOT_SOURCE.to_owned(),
            record: network.to_owned(),
        },
        network: network.to_owned(),
        sources: Vec::new(),
        providers: vec!["clams:journal-process:v1".into()],
        range_start: None,
        range_end: None,
        transaction_history_complete: group
            .iter()
            .all(|source| source.scope.transaction_history_complete),
    };
    for source in group {
        combined
            .sources
            .extend(source.scope.sources.iter().cloned());
        combined
            .providers
            .extend(source.scope.providers.iter().cloned());
    }
    combined
        .sources
        .sort_by(|left, right| (&left.source, left.wallet).cmp(&(&right.source, right.wallet)));
    combined
        .sources
        .dedup_by(|left, right| left.source == right.source && left.wallet == right.wallet);
    combined.providers.sort();
    combined.providers.dedup();
    let source_count = combined.sources.len();
    (combined, source_count)
}

#[doc = r" Whether every source in the group is a configured xpub, descriptor or Address"]
#[doc = r" wallet, the only groups whose scans assert complete channel coverage."]
pub(super) fn ordinary_wallet_group(group: &[Source]) -> bool {
    group.iter().all(Source::is_ordinary_wallet)
}

#[doc = r" Whether transaction `txid` takes the ordinary-wallet fallbacks: whether every source"]
#[doc = r" whose wallet observes it is an ordinary wallet, so each wallet's fallbacks reach its"]
#[doc = r" own transactions and no other source strips them. The `reporting` nodes are left out:"]
#[doc = r" their own records show it is an ordinary wallet transaction of theirs. A transaction no"]
#[doc = r" other source observes, such as one only a channel row names, takes them only when every"]
#[doc = r" source is an ordinary wallet."]
pub(super) fn transaction_defaults(
    group: &[Source],
    transaction: &crate::projection::process_bitcoin::EvidenceGroup,
    (txid, reporting): (&str, &[clams_ledger::ConnectionId]),
    limits: NativeTransactionLimits,
) -> bool {
    let observers = observers(group, transaction, txid, limits);
    let observing = group
        .iter()
        .filter(|source| {
            observers.contains(&source.connection_id) && !reporting.contains(&source.connection_id)
        })
        .collect::<Vec<_>>();
    if observing.is_empty() {
        ordinary_wallet_group(group)
    } else {
        observing.into_iter().all(Source::is_ordinary_wallet)
    }
}

#[doc = r" The wallets whose sources retain an observation of transaction `txid` itself, not"]
#[doc = r" only of a parent it spends. A native row that does not decode counts as observing."]
fn observers(
    group: &[Source],
    transaction: &crate::projection::process_bitcoin::EvidenceGroup,
    txid: &str,
    limits: NativeTransactionLimits,
) -> std::collections::BTreeSet<clams_ledger::ConnectionId> {
    let wallet_of = |evidence: &ArchiveEvidence| {
        group
            .iter()
            .flat_map(|source| &source.scope.sources)
            .find(|binding| binding.source == evidence.source)
            .map(|binding| binding.wallet)
    };
    transaction
        .records
        .iter()
        .filter_map(|record| match record {
            BitcoinArchiveRecord::Transaction(input) if input.txid == txid => {
                wallet_of(&input.evidence)
            }
            BitcoinArchiveRecord::NativeTransaction(input)
                if native_txid(input, limits).map_or(true, |native| native == txid) =>
            {
                wallet_of(&input.evidence)
            }
            BitcoinArchiveRecord::Transaction(_)
            | BitcoinArchiveRecord::NativeTransaction(_)
            | BitcoinArchiveRecord::Scope(_)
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
            | BitcoinArchiveRecord::ChainMovement(_) => None,
        })
        .collect()
}

#[doc = r" The transaction a native wallet row reports."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Fails when the row does not decode within `limits`."]
fn native_txid(
    input: &clams_bitcoin::archive::NativeTransactionInput,
    limits: NativeTransactionLimits,
) -> Result<String, clams_source::transactions::TransactionDecodeError> {
    let kind = match input.kind {
        clams_bitcoin::archive::ArchiveTransactionKind::ClnListTransactions => {
            NativeTransactionKind::ClnListTransactions
        }
        clams_bitcoin::archive::ArchiveTransactionKind::LndGetTransactions => {
            NativeTransactionKind::LndGetTransactions
        }
    };
    decode_native_transaction_identity(&input.payload, kind, limits)
        .map(|record| record.transaction().compute_txid().to_string())
}

pub(super) fn archive_options(
    (asset, chart): (clams_ledger::AssetId, clams_chart::ChartOfAccounts),
    group: &[Source],
    source_count: usize,
) -> Result<BitcoinArchiveOptions, ProjectionError> {
    let user_rules = crate::connection_policy::accounts::user_rules(
        group
            .iter()
            .filter_map(|source| Some((source.connection_id, source.accounts.as_ref()?))),
    )
    .map_err(ProjectionError::invalid_because(
        "connection policy unknown-counterparty accounts are invalid; set the policy again",
    ))?;
    let mut options = BitcoinArchiveOptions::new(asset, chart, user_rules);
    options.apply_wallet_defaults(ordinary_wallet_group(group));
    let ownership = options.preparation.ownership;
    options.preparation.ownership = clams_bitcoin::OwnershipLimits::try_new(
        ownership.max_sources().max(source_count),
        ownership.max_claims(),
        ownership.max_script_bytes(),
    )
    .map_err(ProjectionError::invalid_because(
        "Bitcoin source mapping limit is invalid",
    ))?;
    Ok(options)
}

pub(super) fn finish(prepared: &mut Prepared, issues: Issues) {
    prepared.unit_issues.extend(issues.finish());
}

pub(super) fn allocation(
    group: &[Source],
    txid: &str,
) -> Result<Option<clams_core::bitcoin::AllocationClaim>, ProjectionError> {
    let mut allocations = group.iter().filter_map(|source| {
        source
            .policy
            .as_ref()?
            .allocations
            .get(txid)
            .map(|value| (source, value))
    });
    let Some((source, value)) = allocations.next() else {
        return Ok(None);
    };
    if allocations.any(|(_, other)| other != value) {
        return Err(ProjectionError::InvalidRequest(
            "conflicting collaborative allocations; set the same allocation for this transaction on every connection",
        ));
    }
    let evidence = clams_bitcoin::EvidenceRef::try_new(
        clams_bitcoin::SourceId::try_new(&crate::connections::bitcoin_policy::policy_source(
            source.connection_id,
        ))
        .map_err(ProjectionError::invalid_because("policy source is invalid"))?,
        &format!("policy:allocation:{txid}"),
    )
    .map_err(ProjectionError::invalid_because(
        "allocation policy reference is invalid",
    ))?;
    Ok(Some(clams_core::bitcoin::AllocationClaim {
        value: value.clone(),
        evidence,
    }))
}

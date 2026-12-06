#![doc = r" Plans a Bitcoin network whose sources are all chain archives, one transaction at a time, straight from one archive scan."]

use super::{
    BitcoinArchiveOptions, Prepared, ProjectionError, Source,
    issues::Issues,
    network::{self, Inputs},
    node_wallet::NodeWalletDecision,
    outcomes::{self, Planned},
    scan::{ArchivedTransaction, Scan},
};
use crate::projection::PushJournal;
use clams_bitcoin::archive::BitcoinArchiveScope;
use clams_journal::rules::AccountRules;
use std::collections::BTreeSet;

struct Planning<'a> {
    network: &'a str,
    #[doc = r" The network's options, whose fallbacks each transaction sets for itself."]
    options: BitcoinArchiveOptions,
    scope: &'a BitcoinArchiveScope,
    rules: &'a AccountRules,
    group: &'a [Source],
    asset: clams_ledger::AssetId,
    archived: &'a super::node_wallet::ArchivedCloses,
    mapped_lifecycle: BTreeSet<String>,
    claims: super::node_wallet::Claims,
    issues: Issues,
    sorter: &'a mut PushJournal<'a>,
}

impl Planning<'_> {
    #[doc = r" The bounds a native wallet row decodes within."]
    const fn native_limits(&self) -> clams_source::transactions::NativeTransactionLimits {
        clams_source::transactions::NativeTransactionLimits {
            max_payload_bytes: self.options.preparation.processing.max_native_record_bytes,
            max_transaction_bytes: self
                .options
                .preparation
                .processing
                .bitcoin
                .normalization()
                .max_transaction_bytes(),
        }
    }

    #[doc = r" Plans one transaction group: a node-wallet outcome, else an ordinary journal or issue."]
    fn plan(&mut self, next: &ArchivedTransaction) -> Result<(), ProjectionError> {
        self.options.allocation = network::allocation(self.group, &next.txid)?;
        self.options
            .apply_wallet_defaults(network::transaction_defaults(
                self.group,
                &next.group,
                (&next.txid, &[]),
                self.native_limits(),
            ));
        let decision = super::node_wallet::prepare(
            &next.group,
            (self.archived, &mut self.claims),
            &next.txid,
            self.group,
            (&self.options, self.asset),
        )?;
        match decision {
            NodeWalletDecision::Outcome(decision) => {
                let specialized = decision.into_specialized(self.network, &next.txid)?;
                let settled = outcomes::settle(self.network, &next.txid, specialized)?;
                for journal in settled.journals {
                    (self.sorter)(journal, None)?;
                }
                self.issues.push(&next.group, settled.issues);
                return Ok(());
            }
            NodeWalletDecision::Shared(nodes) => {
                self.options
                    .apply_wallet_defaults(network::transaction_defaults(
                        self.group,
                        &next.group,
                        (&next.txid, &nodes),
                        self.native_limits(),
                    ));
            }
            NodeWalletDecision::Nothing => {}
        }
        if let Some(outcome) =
            outcomes::lifecycle_outcome(&next.group, &next.txid, &self.options, (self.scope, None))?
        {
            let settled = outcomes::settle(self.network, &next.txid, (outcome, Vec::new()))?;
            for journal in settled.journals {
                (self.sorter)(journal, None)?;
            }
            self.issues.push(&next.group, settled.issues);
            return Ok(());
        }
        if self.mapped_lifecycle.contains(&next.txid) {
            let issue = super::node_wallet::mapped_lifecycle_review(self.network, &next.txid)?;
            self.issues.push(&next.group, vec![issue]);
            return Ok(());
        }
        match outcomes::plan_ordinary(
            self.network,
            &next.group,
            &next.txid,
            &self.options,
            self.rules,
        )? {
            Planned::Posted(journal) => (self.sorter)(*journal, None)?,
            Planned::Skipped => {}
            Planned::Issue(issue) => self.issues.push(&next.group, vec![*issue]),
        }
        Ok(())
    }
}

pub(super) fn run(
    input: Inputs<'_>,
    prepared: &mut Prepared,
    asset: clams_ledger::AssetId,
    archived: &super::node_wallet::ArchivedCloses,
) -> Result<(), ProjectionError> {
    let Inputs {
        engine,
        network: network_name,
        group,
        sorter,
        cancellation,
        dirty,
    } = input;
    let (combined, source_count) = network::archive_scope(network_name, group);
    let chart =
        crate::chart_edit::read_chart(&engine.read().map_err(ProjectionError::SourceStorage)?)
            .map_err(ProjectionError::SourceStorage)?;
    let options = network::archive_options((asset, chart), group, source_count)?;
    let rules = super::super::bitcoin::prepare::prepare_rules(&combined, &options).map_err(
        ProjectionError::invalid_because("Bitcoin standard rule configuration is invalid"),
    )?;
    let mut scan = Scan::open(
        engine,
        group,
        combined.clone(),
        network::ordinary_wallet_group(group),
    )?;
    let selection = match dirty {
        Some(dirty) if !dirty.units.networks.contains(network_name) => {
            let selection =
                super::incremental::select(engine, &scan, (network_name, group), dirty)?;
            if selection.is_empty() {
                return Ok(());
            }
            scan.select(&selection)?;
            Some(selection)
        }
        Some(_) | None => None,
    };
    let mut planning = Planning {
        network: network_name,
        options,
        scope: &combined,
        rules: &rules,
        group,
        asset,
        archived,
        mapped_lifecycle: engine
            .store
            .lightning_csv_lifecycle_transactions(network_name)
            .map_err(ProjectionError::SourceStorage)?
            .into_iter()
            .map(|txid| txid.to_string())
            .collect(),
        claims: super::node_wallet::Claims::default(),
        issues: Issues::new(group),
        sorter,
    };
    let only = selection.as_ref();
    for next in scan.unheld(only)? {
        planning.plan(&next)?;
    }
    while let Some(next) = scan.next_group()? {
        if cancellation.is_cancelled() {
            return Err(ProjectionError::Cancelled { artifact: None });
        }
        planning.plan(&next)?;
    }
    let issues = planning.issues;
    network::finish(prepared, issues);
    Ok(())
}

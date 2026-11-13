#![doc = "Prepares Bitcoin accounting rules from the archive scope's wallets."]

use super::super::records;
use super::{BitcoinArchiveOptions, display};
use crate::projection::process_bitcoin::EvidenceGroup;
use clams_bitcoin::archive::{BitcoinArchiveScope, FundingFeeSourceInput, FundingPartyScopeInput};
use clams_core::{StandardRuleConnections, build_standard_rules};
use clams_journal::rules::AccountRules;
use clams_ledger::ConnectionId;

pub(crate) fn prepare_rules(
    scope: &clams_bitcoin::archive::BitcoinArchiveScope,
    options: &BitcoinArchiveOptions,
) -> Result<AccountRules, String> {
    if scope.sources.len() > options.preparation.ownership.max_sources() {
        return Err("source mapping count exceeds preparation bound".into());
    }
    let wallets = scope
        .sources
        .iter()
        .map(|source| source.wallet)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    clams_core::build_standard_bitcoin_rules(
        &options.chart,
        &wallets,
        options.user_rules.for_wallets(&wallets),
    )
    .map_err(display)
}

struct RuleWallets {
    on_chain: std::collections::BTreeSet<ConnectionId>,
    lightning: std::collections::BTreeSet<ConnectionId>,
    channel_claims: std::collections::BTreeSet<ConnectionId>,
}

impl RuleWallets {
    fn from_scope(scope: &BitcoinArchiveScope) -> Self {
        Self {
            on_chain: scope.sources.iter().map(|source| source.wallet).collect(),
            lightning: std::collections::BTreeSet::new(),
            channel_claims: std::collections::BTreeSet::new(),
        }
    }

    fn add_party(&mut self, party: &FundingPartyScopeInput) {
        if let FundingPartyScopeInput::Owned {
            lightning_wallet,
            onchain_wallet,
        } = *party
        {
            self.on_chain.insert(onchain_wallet);
            self.lightning.insert(lightning_wallet);
            self.channel_claims.insert(onchain_wallet);
            self.channel_claims.insert(lightning_wallet);
        }
    }

    fn build(self, options: &BitcoinArchiveOptions) -> Result<AccountRules, String> {
        let on_chain = self.on_chain.into_iter().collect::<Vec<_>>();
        let lightning = self.lightning.into_iter().collect::<Vec<_>>();
        let channel_claims = self.channel_claims.into_iter().collect::<Vec<_>>();
        let known = on_chain
            .iter()
            .chain(&lightning)
            .chain(&channel_claims)
            .copied()
            .collect::<Vec<_>>();
        build_standard_rules(
            &options.chart,
            StandardRuleConnections {
                on_chain: &on_chain,
                lightning: &lightning,
                channel_claims: &channel_claims,
            },
            options.user_rules.for_wallets(&known),
        )
        .map_err(display)
    }
}

pub(crate) fn prepare_funding_rules(
    group: &EvidenceGroup,
    scope: &BitcoinArchiveScope,
    options: &BitcoinArchiveOptions,
) -> Result<AccountRules, String> {
    let mut wallets = RuleWallets::from_scope(scope);
    for application in group
        .records
        .iter()
        .filter_map(records::funding_application)
    {
        for channel in &application.channels {
            for party in &channel.parties {
                wallets.add_party(&party.party);
            }
        }
        for fee in &application.fees {
            if let FundingFeeSourceInput::Wallet(wallet) = fee.source {
                wallets.on_chain.insert(wallet);
            }
        }
    }
    wallets.build(options)
}

pub(crate) fn prepare_closing_rules(
    group: &EvidenceGroup,
    scope: &BitcoinArchiveScope,
    options: &BitcoinArchiveOptions,
) -> Result<AccountRules, String> {
    let mut wallets = RuleWallets::from_scope(scope);
    for parties in group.records.iter().filter_map(|record| {
        records::closing_application(record).map(|application| &application.parties)
    }) {
        for party in parties {
            wallets.add_party(&party.party);
        }
    }
    wallets.build(options)
}

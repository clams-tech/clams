#![doc = r" The stable unit issues of one Bitcoin network, each attributed to the one source that owns it."]
#![doc = r""]
#![doc = r" A transaction's issues belong to the lowest group connection whose wallet or"]
#![doc = r" provider evidence observed or owns that transaction. An issue with no such owner"]
#![doc = r" belongs to no connection; a source's outcome counts it only when it is the network's only source."]

use super::{ConnectionId, Source};
use crate::projection::process_bitcoin::EvidenceGroup;
use clams_bitcoin::archive::BitcoinArchiveRecord;
use clams_journal::artifact::UnitIssue;
use std::collections::BTreeMap;

#[doc = r" Every issue of one network in one process run, each stored once under its stable key."]
pub(super) struct Issues {
    owners: IssueOwners,
    items: BTreeMap<String, UnitIssue>,
}

impl Issues {
    pub(super) fn new(group: &[Source]) -> Self {
        Self {
            owners: IssueOwners::new(group),
            items: BTreeMap::new(),
        }
    }

    #[doc = r" Records the issues raised for one transaction group under the source that owns it."]
    pub(super) fn push(&mut self, transaction: &EvidenceGroup, raised: Vec<UnitIssue>) {
        let owner = self.owners.owner(transaction);
        for mut issue in raised {
            issue.connection_id = owner;
            self.items.insert(issue.issue_key.clone(), issue);
        }
    }

    #[doc = r" The issues, by stable key."]
    pub(super) fn finish(self) -> Vec<UnitIssue> {
        self.items.into_values().collect()
    }
}

struct IssueOwners {
    evidence: BTreeMap<String, ConnectionId>,
}

impl IssueOwners {
    fn new(group: &[Source]) -> Self {
        let members = group
            .iter()
            .map(|source| source.connection_id)
            .collect::<Vec<_>>();
        let mut evidence = BTreeMap::new();
        for source in group {
            for wallet in &source.scope.sources {
                if members.contains(&wallet.wallet) {
                    evidence
                        .entry(wallet.source.clone())
                        .or_insert(wallet.wallet);
                }
            }
            for provider in &source.scope.providers {
                evidence
                    .entry(provider.clone())
                    .or_insert(source.connection_id);
            }
        }
        Self { evidence }
    }

    fn owner(&self, transaction: &EvidenceGroup) -> Option<ConnectionId> {
        transaction
            .records
            .iter()
            .filter_map(evidence_source)
            .filter_map(|source| self.evidence.get(source).copied())
            .min()
    }
}

fn evidence_source(record: &BitcoinArchiveRecord) -> Option<&str> {
    if let BitcoinArchiveRecord::NativeTransaction(input) = record {
        return Some(&input.evidence.source);
    }
    if let BitcoinArchiveRecord::Transaction(input) = record {
        return Some(&input.evidence.source);
    }
    if let BitcoinArchiveRecord::Ownership(input) = record
        && input.owned
    {
        return Some(&input.evidence.source);
    }
    None
}

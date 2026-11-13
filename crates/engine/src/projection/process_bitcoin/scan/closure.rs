#![doc = r" The policy records and transactions a group reaches through the evidence its applications reference."]

use super::{Scan, group::Keys, invalid, policy::PolicyKeys};
use crate::ProjectionError;
use bitcoin::Txid;
use clams_bitcoin::archive::ArchiveEvidence;
use std::collections::BTreeSet;

#[doc = r" Most rounds of following evidence references before the group is rejected as nested too deeply."]
const REFERENCE_DEPTH: usize = 64;

#[doc = r" What one group selects from policy, and the transactions beyond its own and its parents' that it reaches."]
pub(super) struct Reached {
    pub chosen: Vec<BTreeSet<usize>>,
    pub txids: BTreeSet<Txid>,
}

impl Scan<'_> {
    #[doc = r" Whether any source's policy carries a funding or closing application."]
    pub(super) fn has_applications(&self) -> bool {
        self.sources
            .iter()
            .any(|source| source.policy.targets().next().is_some())
    }

    #[doc = r" Selects each source's policy records for `keys`, then follows the evidence the selected"]
    #[doc = r" applications reference: the records carrying it, and the other records of the transactions it names."]
    pub(super) fn reach(&self, keys: &Keys) -> Result<Reached, ProjectionError> {
        let policy_keys = PolicyKeys {
            txids: &keys.txids,
            scripts: &keys.scripts,
            outpoints: &keys.outpoints,
            spent: &keys.spent,
        };
        let mut reached = Reached {
            chosen: self
                .sources
                .iter()
                .map(|source| source.policy.select(&policy_keys))
                .collect(),
            txids: BTreeSet::new(),
        };
        if !self.has_applications() {
            return Ok(reached);
        }
        for _ in 0..REFERENCE_DEPTH {
            if !self.follow(&mut reached, keys)? {
                return Ok(reached);
            }
        }
        Err(invalid("lifecycle evidence references nest too deeply"))
    }

    fn follow(&self, reached: &mut Reached, keys: &Keys) -> Result<bool, ProjectionError> {
        let wanted = self
            .sources
            .iter()
            .zip(&reached.chosen)
            .flat_map(|(source, chosen)| source.policy.references(chosen))
            .cloned()
            .collect::<BTreeSet<ArchiveEvidence>>();
        let mut grew = false;
        for evidence in &wanted {
            for (source, chosen) in self.sources.iter().zip(&mut reached.chosen) {
                for position in source.policy.with_evidence(evidence) {
                    grew |= chosen.insert(*position);
                }
            }
            let Some(id) = self.archived_txid(evidence)? else {
                continue;
            };
            if keys.txids.contains(&id) || !reached.txids.insert(id) {
                continue;
            }
            grew = true;
            for (source, chosen) in self.sources.iter().zip(&mut reached.chosen) {
                chosen.extend(source.policy.aliased(&id).iter().copied());
            }
        }
        Ok(grew)
    }

    #[doc = r" Loads the archived transactions `keys` reaches through application evidence, when not retained."]
    pub(super) fn reload_referenced(&mut self, keys: &Keys) -> Result<(), ProjectionError> {
        for id in self.reach(keys)?.txids {
            if !self.retained.contains_key(&id) {
                self.reload(id)?;
            }
        }
        Ok(())
    }
}

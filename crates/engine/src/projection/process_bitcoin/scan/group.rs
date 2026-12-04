#![doc = r" Building one transaction's archive group from the retained archive rows of every source."]

use super::{Archived, ArchivedTransaction, Scan, invalid, source::Rows};
use crate::{
    ProjectionError,
    connections::chain_archive::ownership_record,
    projection::process_bitcoin::{EvidenceGroup, SpendCandidate},
};
use bitcoin::{OutPoint, Txid, hashes::Hash as _};
use clams_bitcoin::archive::{
    ArchiveEvidence, ArchiveOutPoint, ArchiveOwnershipTarget, BitcoinArchiveRecord,
};
use std::collections::BTreeSet;

pub(super) struct Keys {
    pub(super) txids: BTreeSet<Txid>,
    pub(super) scripts: BTreeSet<Vec<u8>>,
    pub(super) outpoints: BTreeSet<OutPoint>,
    pub(super) spent: BTreeSet<OutPoint>,
    imported_prevouts: Vec<BitcoinArchiveRecord>,
    parents: Vec<Txid>,
}

impl Keys {
    #[doc = r" The keys of a transaction no archive holds: only its own identity."]
    fn detached(txid: Txid) -> Self {
        Self {
            txids: BTreeSet::from([txid]),
            scripts: BTreeSet::new(),
            outpoints: BTreeSet::new(),
            spent: BTreeSet::new(),
            imported_prevouts: Vec::new(),
            parents: Vec::new(),
        }
    }
}

impl Scan<'_> {
    pub(super) fn build(&self, txid: Txid) -> Result<ArchivedTransaction, ProjectionError> {
        let archived = self.archived(&txid)?;
        let keys = self.keys(txid, archived)?;
        self.group(txid, &keys, spend_candidates(txid, archived))
    }

    #[doc = r" The group of a transaction no source archive holds: the scope and the policy records naming it."]
    pub(super) fn detached(&mut self, txid: Txid) -> Result<ArchivedTransaction, ProjectionError> {
        let mut keys = Keys::detached(txid);
        for source in &self.sources {
            keys.outpoints.extend(source.policy.movement_points(txid));
        }
        self.reload_referenced(&keys)?;
        self.group(txid, &keys, Vec::new())
    }

    #[doc = r" Loads what the group of the archived `txid` reaches through application evidence."]
    pub(super) fn reload_references(&mut self, txid: Txid) -> Result<(), ProjectionError> {
        if !self.has_applications() {
            return Ok(());
        }
        let archived = self.archived(&txid)?;
        let keys = self.keys(txid, archived)?;
        self.reload_referenced(&keys)
    }

    fn group(
        &self,
        txid: Txid,
        keys: &Keys,
        spend_candidates: Vec<SpendCandidate>,
    ) -> Result<ArchivedTransaction, ProjectionError> {
        let reached = self.reach(keys)?;
        let mut records = vec![BitcoinArchiveRecord::Scope(self.scope.clone())];
        records.extend(keys.imported_prevouts.iter().cloned());
        for (position, source) in self.sources.iter().enumerate() {
            records.extend(self.ownership(position, keys)?);
            records.extend(self.transactions(position, txid, (keys, &reached.txids))?);
            records.extend(source.coverage.iter().cloned());
            if let Some(chosen) = reached.chosen.get(position) {
                records.extend(source.policy.records(chosen));
            }
        }
        Ok(ArchivedTransaction {
            txid: txid.to_string(),
            group: EvidenceGroup {
                records,
                spend_candidates,
            },
        })
    }

    fn archived(&self, txid: &Txid) -> Result<&Archived, ProjectionError> {
        self.retained.get(txid).ok_or(invalid(
            "archived transaction left the scan before its turn",
        ))
    }

    fn keys(&self, txid: Txid, archived: &Archived) -> Result<Keys, ProjectionError> {
        let mut keys = Keys {
            txids: BTreeSet::from([txid]),
            scripts: BTreeSet::new(),
            outpoints: BTreeSet::new(),
            spent: BTreeSet::new(),
            imported_prevouts: Vec::new(),
            parents: Vec::new(),
        };
        for (vout, output) in (0_u32..).zip(&archived.transaction.output) {
            keys.scripts.insert(output.script_pubkey.to_bytes());
            keys.outpoints.insert(OutPoint::new(txid, vout));
        }
        for input in &archived.transaction.input {
            let point = input.previous_output;
            if point.is_null() {
                continue;
            }
            keys.txids.insert(point.txid);
            keys.outpoints.insert(point);
            keys.spent.insert(point);
            let parent = self
                .retained
                .get(&point.txid)
                .filter(|_| point.txid != txid);
            if let Some(parent) = parent {
                if !keys.parents.contains(&point.txid) {
                    keys.parents.push(point.txid);
                }
                if let Some(output) = output_at(&parent.transaction, point.vout) {
                    keys.scripts.insert(output.script_pubkey.to_bytes());
                }
            }
        }
        keys.parents.sort_by_key(|id| id.to_byte_array());
        keys.imported_prevouts = self.statement_prevouts(txid, archived, &mut keys.scripts)?;
        Ok(keys)
    }

    fn statement_prevouts(
        &self,
        txid: Txid,
        archived: &Archived,
        scripts: &mut BTreeSet<Vec<u8>>,
    ) -> Result<Vec<BitcoinArchiveRecord>, ProjectionError> {
        let mut records = Vec::new();
        for (position, inputs) in &archived.statement_inputs {
            let source = self
                .sources
                .get(*position)
                .ok_or(invalid("scan source index is out of range"))?;
            let Rows::Chain { scope, archive_id } = &source.rows else {
                continue;
            };
            let mut outputs = Vec::new();
            for input in inputs {
                let point = input.outpoint;
                let output = self
                    .retained
                    .get(&point.txid)
                    .and_then(|parent| output_at(&parent.transaction, point.vout))
                    .unwrap_or(&input.output);
                let script_pubkey = output.script_pubkey.to_bytes();
                scripts.insert(script_pubkey.clone());
                outputs.push(clams_bitcoin::archive::ArchiveSpentOutput {
                    outpoint: ArchiveOutPoint {
                        txid: point.txid.to_string(),
                        vout: point.vout,
                    },
                    value_sats: output.value.to_sat(),
                    script_pubkey,
                });
            }
            if !outputs.is_empty() {
                records.push(crate::connections::chain_archive::spent_record(
                    scope, archive_id, txid, outputs,
                )?);
            }
        }
        Ok(records)
    }

    fn ownership(
        &self,
        position: usize,
        keys: &Keys,
    ) -> Result<Vec<BitcoinArchiveRecord>, ProjectionError> {
        let Some(source) = self.sources.get(position) else {
            return Err(invalid("scan source index is out of range"));
        };
        let Rows::Chain { scope, archive_id } = &source.rows else {
            return Ok(Vec::new());
        };
        if keys.scripts.is_empty() {
            return Ok(Vec::new());
        }
        let refs: Vec<&[u8]> = keys.scripts.iter().map(Vec::as_slice).collect();
        let mut found = BTreeSet::new();
        for chunk in refs.chunks(clams_storage_sqlite::MAX_CHECKPOINT_ITEMS) {
            let matches = source
                .store
                .watched_scripts_for_scripts(scope.connection_id, chunk)
                .map_err(ProjectionError::SourceStorage)?;
            for script in matches.into_iter().filter(|script| {
                crate::connections::chain_archive::asserted(scope.ownership, script)
            }) {
                found.insert((script.member, script.index, script.script));
            }
        }
        found
            .into_iter()
            .map(|(member, index, script)| {
                ownership_record(scope, archive_id, member, index, &script).map_err(
                    ProjectionError::invalid_because("ownership receipt could not be encoded"),
                )
            })
            .collect()
    }

    fn transactions(
        &self,
        position: usize,
        txid: Txid,
        (keys, referenced): (&Keys, &BTreeSet<Txid>),
    ) -> Result<Vec<BitcoinArchiveRecord>, ProjectionError> {
        let mut rows = keys
            .parents
            .iter()
            .chain(referenced)
            .copied()
            .chain(std::iter::once(txid))
            .filter_map(|id| self.retained.get(&id).map(|archived| (id, archived)))
            .flat_map(|(id, archived)| {
                archived
                    .records
                    .iter()
                    .filter(move |(source, _)| *source == position)
                    .map(move |(_, rows)| (archived.height, id.to_byte_array(), rows))
            })
            .collect::<Vec<_>>();
        rows.sort_by_key(|(height, key, _)| (*height, *key));
        let mut found = Vec::new();
        for record in rows.into_iter().flat_map(|(_, _, records)| records.iter()) {
            if names_group_outpoint(record, keys)? {
                found.push(record.clone());
            }
        }
        Ok(found)
    }

    #[doc = r" Reads back the parents of `txid` that are not in the current block."]
    #[doc = r""]
    #[doc = r" A spend of an earlier block's output finds the parent's outputs. Each parent is looked up by"]
    #[doc = r" key in the archive of every source and dropped again at the end of the block."]
    pub(super) fn reload_parents(&mut self, txid: Txid) -> Result<(), ProjectionError> {
        let Some(archived) = self.retained.get(&txid) else {
            return Ok(());
        };
        let mut missing = archived
            .transaction
            .input
            .iter()
            .map(|input| input.previous_output)
            .filter(|point| {
                !point.is_null() && point.txid != txid && !self.retained.contains_key(&point.txid)
            })
            .map(|point| point.txid)
            .collect::<Vec<_>>();
        missing.sort_by_key(|id| id.to_byte_array());
        missing.dedup();
        for parent in missing {
            self.reload(parent)?;
        }
        Ok(())
    }

    pub(super) fn reload(&mut self, id: Txid) -> Result<(), ProjectionError> {
        for position in 0..self.sources.len() {
            let Some(entry) = self
                .sources
                .get(position)
                .map(|source| source.lookup(id))
                .transpose()?
                .flatten()
            else {
                continue;
            };
            let (decoded, rows) = self.decode_row(position, &entry)?;
            self.retained
                .entry(id)
                .or_insert_with(|| Archived {
                    transaction: decoded,
                    statement_inputs: Vec::new(),
                    height: entry.height,
                    records: Vec::new(),
                })
                .records
                .push((position, rows));
        }
        Ok(())
    }
}

#[doc = r" Whether `record` belongs to the group: all records do except an outpoint ownership claim of an"]
#[doc = r" output the group neither spends nor creates."]
fn names_group_outpoint(
    record: &BitcoinArchiveRecord,
    keys: &Keys,
) -> Result<bool, ProjectionError> {
    let BitcoinArchiveRecord::Ownership(input) = record else {
        return Ok(true);
    };
    let ArchiveOwnershipTarget::OutPoint(point) = &input.target else {
        return Ok(true);
    };
    let txid = point
        .txid
        .parse::<Txid>()
        .map_err(ProjectionError::invalid_because(
            "an ownership claim names a non-canonical transaction id",
        ))?;
    Ok(keys.outpoints.contains(&OutPoint::new(txid, point.vout)))
}

fn output_at(transaction: &bitcoin::Transaction, vout: u32) -> Option<&bitcoin::TxOut> {
    usize::try_from(vout).map_or(None, |index| transaction.output.get(index))
}

fn spend_candidates(txid: Txid, archived: &Archived) -> Vec<SpendCandidate> {
    archived
        .records
        .iter()
        .flat_map(|(_, records)| records)
        .filter_map(|record| {
            if let BitcoinArchiveRecord::Transaction(input) = record {
                Some(&input.evidence)
            } else if let BitcoinArchiveRecord::NativeTransaction(input) = record {
                Some(&input.evidence)
            } else {
                None
            }
        })
        .flat_map(|evidence| {
            archived
                .transaction
                .input
                .iter()
                .filter(|input| !input.previous_output.is_null())
                .map(move |input| SpendCandidate {
                    outpoint: ArchiveOutPoint {
                        txid: input.previous_output.txid.to_string(),
                        vout: input.previous_output.vout,
                    },
                    txid: txid.to_string(),
                    evidence: ArchiveEvidence {
                        source: evidence.source.clone(),
                        record: evidence.record.clone(),
                    },
                })
        })
        .collect()
}

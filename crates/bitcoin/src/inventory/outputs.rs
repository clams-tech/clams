#![doc = r" The bounded previous-output inventory and its deterministic resolution."]

use std::collections::BTreeMap;
use std::slice;
use std::sync::Arc;

use bitcoin::{Network, OutPoint, Txid, Wtxid};

use super::spent::SpentGroup;
use super::{
    InventoryError, InventoryLimits, PrevoutError, ResolvedPrevout, SpentOutputRecord,
    TransactionRecord,
};
use crate::EvidenceRef;

#[doc = r" A bounded inventory of previous outputs borrowed from or supplied by the caller."]
#[doc = r""]
#[doc = r" Full previous transactions supply every output they create. Spent-output"]
#[doc = r" records supply one output each, as a trusted chain source reported it with"]
#[doc = r" the spending transaction. Both resolve to the same output and evidence."]
#[doc = r""]
#[doc = r" `network` is an explicit caller assertion for downstream address handling."]
#[doc = r" Raw Bitcoin transactions do not intrinsically identify their network."]
#[derive(Clone, Debug)]
pub struct PrevoutInventory<'a> {
    network: Network,
    limits: InventoryLimits,
    records: Vec<TransactionRecord<'a>>,
    by_txid: BTreeMap<Txid, TransactionGroup>,
    spent: Vec<SpentOutputRecord>,
    by_outpoint: BTreeMap<OutPoint, SpentGroup>,
}

#[derive(Clone, Debug)]
struct TransactionGroup {
    indexes: Vec<usize>,
    selected: usize,
    selected_wtxid: Wtxid,
    evidence: Arc<[EvidenceRef]>,
}

impl<'a> PrevoutInventory<'a> {
    #[doc = r" Validates bounds and evidence identity consistency, then builds an inventory."]
    #[doc = r""]
    #[doc = r" Record count and sizes are checked before indexes are allocated or"]
    #[doc = r" transaction identifiers are computed. Exact repeated observations are"]
    #[doc = r" retained once, while reuse of an evidence identity for changed facts fails."]
    #[doc = r" The submitted record limit counts transaction and spent-output records"]
    #[doc = r" together, before that idempotent deduplication."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`InventoryError`] when a resource bound is exceeded or an evidence"]
    #[doc = r" identity is reused for contradictory facts."]
    pub fn try_new(
        network: Network,
        transactions: Vec<TransactionRecord<'a>>,
        spent: Vec<SpentOutputRecord>,
        limits: InventoryLimits,
    ) -> Result<Self, InventoryError> {
        check_bounds(&transactions, &spent, limits)?;
        let records = retained_transactions(transactions)?;
        let spent = retained_spent(spent)?;
        let mut by_txid = BTreeMap::<Txid, TransactionGroup>::new();
        for (index, record) in records.iter().enumerate() {
            let txid = record.transaction.compute_txid();
            let wtxid = record.transaction.compute_wtxid();
            by_txid
                .entry(txid)
                .and_modify(|group| {
                    group.indexes.push(index);
                    if wtxid < group.selected_wtxid {
                        group.selected = index;
                        group.selected_wtxid = wtxid;
                    }
                })
                .or_insert_with(|| TransactionGroup {
                    indexes: vec![index],
                    selected: index,
                    selected_wtxid: wtxid,
                    evidence: Arc::from(Vec::new()),
                });
        }
        for group in by_txid.values_mut() {
            group.indexes.shrink_to_fit();
            group.evidence = group
                .indexes
                .iter()
                .filter_map(|index| records.get(*index))
                .map(|record| record.evidence.clone())
                .collect();
        }
        let mut by_outpoint = BTreeMap::<OutPoint, SpentGroup>::new();
        for record in &spent {
            by_outpoint
                .entry(record.outpoint)
                .or_default()
                .observe(record);
        }
        Ok(Self {
            network,
            limits,
            records,
            by_txid,
            spent,
            by_outpoint,
        })
    }

    #[doc = r" Returns the caller-asserted Bitcoin network."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the resource limits used to construct this inventory."]
    #[must_use]
    pub const fn limits(&self) -> InventoryLimits {
        self.limits
    }

    #[doc = r" Returns retained full-transaction records, including witness variants."]
    #[must_use]
    pub fn records(&self) -> &[TransactionRecord<'a>] {
        &self.records
    }

    #[doc = r" Returns retained spent-output records in evidence and outpoint order."]
    #[must_use]
    pub fn spent_records(&self) -> &[SpentOutputRecord] {
        &self.spent
    }

    #[doc = r" Returns all retained full observations of one transaction in evidence order."]
    #[doc = r""]
    #[doc = r" The indexed lookup is logarithmic in distinct transaction IDs; iteration"]
    #[doc = r" visits only matching observations without hashing or copying transactions."]
    #[doc = r" Its exact length lets consumers bound retention before copying witnesses"]
    #[doc = r" and provenance. Missing identities return an empty iterator. Spent-output"]
    #[doc = r" records never appear here."]
    pub fn records_for_txid(
        &self,
        txid: Txid,
    ) -> impl ExactSizeIterator<Item = &TransactionRecord<'a>> + '_ {
        let indexes = self
            .by_txid
            .get(&txid)
            .map_or(&[][..], |group| group.indexes.as_slice());
        RecordsForTxid {
            records: &self.records,
            indexes: indexes.iter(),
        }
    }

    #[doc = r" Resolves a previous output and merges the evidence of every source."]
    #[doc = r""]
    #[doc = r" A full transaction is consensus data, so its output wins over a spent-output"]
    #[doc = r" record for the same outpoint. Without a full transaction the spent-output"]
    #[doc = r" records must identify a single amount and script. Distinct witness variants with"]
    #[doc = r" the same transaction ID remain in [`Self::records`]; they create identical"]
    #[doc = r" outputs."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`PrevoutError`] when the previous output is absent or when a full"]
    #[doc = r" transaction lacks the output index, or the spent output is ambiguous."]
    pub fn resolve(&self, outpoint: OutPoint) -> Result<ResolvedPrevout<'_>, PrevoutError> {
        let full = self.full_output(outpoint)?;
        let Some(spent) = self.by_outpoint.get(&outpoint) else {
            return full.ok_or(PrevoutError::MissingOutput { outpoint });
        };
        let mut evidence: Vec<EvidenceRef> = spent.evidence().cloned().collect();
        if let Some(full) = &full {
            evidence.extend(full.evidence.iter().cloned());
        }
        evidence.sort_unstable();
        evidence.dedup();
        let output = match full {
            Some(full) => full.output,
            None if spent.candidates.len() > 1 => {
                return Err(PrevoutError::AmbiguousOutput { outpoint, evidence });
            }
            None => spent
                .candidates
                .keys()
                .next()
                .ok_or(PrevoutError::MissingOutput { outpoint })?,
        };
        Ok(ResolvedPrevout {
            outpoint,
            output,
            evidence: Arc::from(evidence),
        })
    }

    fn full_output(&self, outpoint: OutPoint) -> Result<Option<ResolvedPrevout<'_>>, PrevoutError> {
        let Some(group) = self.by_txid.get(&outpoint.txid) else {
            return Ok(None);
        };
        let Some(selected) = self.records.get(group.selected) else {
            return Ok(None);
        };
        let outputs = &selected.transaction.output;
        let out_of_bounds = || PrevoutError::OutputIndexOutOfBounds {
            outpoint,
            output_count: outputs.len(),
            evidence: group.evidence.to_vec(),
        };
        let Ok(index) = usize::try_from(outpoint.vout) else {
            return Err(out_of_bounds());
        };
        let output = outputs.get(index).ok_or_else(out_of_bounds)?;
        Ok(Some(ResolvedPrevout {
            outpoint,
            output,
            evidence: Arc::clone(&group.evidence),
        }))
    }
}

fn check_bounds(
    transactions: &[TransactionRecord<'_>],
    spent: &[SpentOutputRecord],
    limits: InventoryLimits,
) -> Result<(), InventoryError> {
    let count = transactions.len().saturating_add(spent.len());
    if count > limits.max_records {
        return Err(InventoryError::RecordLimitExceeded {
            count,
            max: limits.max_records,
        });
    }
    for (record_index, record) in transactions.iter().enumerate() {
        let size = record.transaction.total_size();
        if size > limits.max_transaction_bytes {
            return Err(InventoryError::TransactionTooLarge {
                record_index,
                size,
                max: limits.max_transaction_bytes,
            });
        }
    }
    for (record_index, record) in spent.iter().enumerate() {
        let size = record.output.size();
        if size > limits.max_transaction_bytes {
            return Err(InventoryError::SpentOutputTooLarge {
                record_index,
                size,
                max: limits.max_transaction_bytes,
            });
        }
    }
    Ok(())
}

fn retained_transactions(
    records: Vec<TransactionRecord<'_>>,
) -> Result<Vec<TransactionRecord<'_>>, InventoryError> {
    let mut by_evidence = BTreeMap::<EvidenceRef, TransactionRecord<'_>>::new();
    for record in records {
        if let Some(existing) = by_evidence.get(&record.evidence) {
            if existing.transaction != record.transaction
                || existing.confirmation != record.confirmation
            {
                return Err(InventoryError::EvidenceConflict {
                    evidence: record.evidence,
                });
            }
            continue;
        }
        by_evidence.insert(record.evidence.clone(), record);
    }
    Ok(by_evidence.into_values().collect())
}

fn retained_spent(
    records: Vec<SpentOutputRecord>,
) -> Result<Vec<SpentOutputRecord>, InventoryError> {
    let mut by_identity = BTreeMap::<(EvidenceRef, OutPoint), SpentOutputRecord>::new();
    for record in records {
        let identity = (record.evidence.clone(), record.outpoint);
        if let Some(existing) = by_identity.get(&identity) {
            if existing.output != record.output {
                return Err(InventoryError::EvidenceConflict {
                    evidence: record.evidence,
                });
            }
            continue;
        }
        by_identity.insert(identity, record);
    }
    Ok(by_identity.into_values().collect())
}

struct RecordsForTxid<'inventory, 'transaction> {
    records: &'inventory [TransactionRecord<'transaction>],
    indexes: slice::Iter<'inventory, usize>,
}

impl<'inventory, 'transaction> Iterator for RecordsForTxid<'inventory, 'transaction> {
    type Item = &'inventory TransactionRecord<'transaction>;

    fn next(&mut self) -> Option<Self::Item> {
        let index = *self.indexes.next()?;
        self.records.get(index)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.indexes.len();
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for RecordsForTxid<'_, '_> {
    fn len(&self) -> usize {
        self.indexes.len()
    }
}

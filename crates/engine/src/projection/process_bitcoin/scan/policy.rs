#![doc = r" A connection's policy records indexed by the keys a transaction group selects them with."]

use super::{super::invalid, references::evidence_references};
use crate::ProjectionError;
use crate::projection::process_bitcoin::archive_record_provenance;
use bitcoin::{OutPoint, Txid};
use clams_bitcoin::archive::{
    ArchiveChannelKind, ArchiveEvidence, ArchiveOutPoint, ArchiveOwnershipTarget,
    BitcoinArchiveRecord, ChainMovementInput, ChannelInput, SupportInput,
};
use clams_source::{
    movements::{MovementKind, decode_cln_movement_record},
    routing::{ChannelRecordKind, decode_channel_record, decode_lnd_closed_channel_record},
};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(super) struct PolicyIndex {
    records: Vec<BitcoinArchiveRecord>,
    global: Vec<usize>,
    by_script: HashMap<Vec<u8>, Vec<usize>>,
    by_outpoint: HashMap<OutPoint, Vec<usize>>,
    by_spend: HashMap<OutPoint, Vec<usize>>,
    by_txid: HashMap<Txid, Vec<usize>>,
    movement_outpoints: HashMap<Txid, (Vec<OutPoint>, bool)>,
    by_alias: HashMap<Txid, Vec<usize>>,
    by_evidence: BTreeMap<ArchiveEvidence, Vec<usize>>,
    targets: BTreeSet<Txid>,
}

pub(super) struct PolicyKeys<'a> {
    pub txids: &'a BTreeSet<Txid>,
    pub scripts: &'a BTreeSet<Vec<u8>>,
    pub outpoints: &'a BTreeSet<OutPoint>,
    pub spent: &'a BTreeSet<OutPoint>,
}

impl PolicyIndex {
    pub(super) fn new(records: Vec<BitcoinArchiveRecord>) -> Result<Self, ProjectionError> {
        let mut index = Self {
            records: Vec::new(),
            global: Vec::new(),
            by_script: HashMap::new(),
            by_outpoint: HashMap::new(),
            by_spend: HashMap::new(),
            by_txid: HashMap::new(),
            movement_outpoints: HashMap::new(),
            by_alias: HashMap::new(),
            by_evidence: BTreeMap::new(),
            targets: BTreeSet::new(),
        };
        for (position, record) in records.iter().enumerate() {
            index.add(position, record)?;
            if let Some((evidence, _)) = archive_record_provenance(record) {
                index
                    .by_evidence
                    .entry(evidence.clone())
                    .or_default()
                    .push(position);
            }
        }
        index.records = records;
        Ok(index)
    }

    pub(super) const fn len(&self) -> usize {
        self.records.len()
    }

    fn add(
        &mut self,
        position: usize,
        record: &BitcoinArchiveRecord,
    ) -> Result<(), ProjectionError> {
        match record {
            BitcoinArchiveRecord::Ownership(input) => match &input.target {
                ArchiveOwnershipTarget::Script(script) => {
                    self.by_script
                        .entry(script.clone())
                        .or_default()
                        .push(position);
                }
                ArchiveOwnershipTarget::OutPoint(outpoint) => {
                    self.by_outpoint
                        .entry(point(outpoint)?)
                        .or_default()
                        .push(position);
                }
            },
            BitcoinArchiveRecord::Purpose(input) => {
                let id = txid(&input.txid)?;
                self.by_txid.entry(id).or_default().push(position);
                self.by_alias.entry(id).or_default().push(position);
            }
            BitcoinArchiveRecord::FundingApplication(input) => {
                self.add_target(position, &input.txid)?;
            }
            BitcoinArchiveRecord::ClosingApplication(input) => {
                self.add_target(position, &input.txid)?;
            }
            BitcoinArchiveRecord::SpendSet(input) => {
                self.by_spend
                    .entry(point(&input.outpoint)?)
                    .or_default()
                    .push(position);
            }
            BitcoinArchiveRecord::ChannelCoverage(_) => self.global.push(position),
            BitcoinArchiveRecord::Channel(input) => {
                for id in channel_txids(input)? {
                    self.by_txid.entry(id).or_default().push(position);
                }
            }
            BitcoinArchiveRecord::Support(input) => {
                for id in support_txids(input)? {
                    self.by_txid.entry(id).or_default().push(position);
                    if input.evidence.record.starts_with("lnd-open-channel:") {
                        self.by_alias.entry(id).or_default().push(position);
                    }
                }
            }
            BitcoinArchiveRecord::ChainMovement(input) => {
                self.add_movement(position, input)?;
            }
            BitcoinArchiveRecord::Scope(_)
            | BitcoinArchiveRecord::NativeTransaction(_)
            | BitcoinArchiveRecord::Transaction(_)
            | BitcoinArchiveRecord::PreviousTransaction(_)
            | BitcoinArchiveRecord::SpentOutputs(_)
            | BitcoinArchiveRecord::Confirmation(_) => {
                return Err(invalid("connection policy record is not scan-eligible"));
            }
        }
        Ok(())
    }

    fn add_movement(
        &mut self,
        position: usize,
        input: &ChainMovementInput,
    ) -> Result<(), ProjectionError> {
        let movement = movement(input)?;
        let chain = movement
            .chain()
            .ok_or(invalid("a chain movement names no outpoint"))?;
        let target = chain.spending_txid().unwrap_or(chain.utxo().txid);
        let (outpoints, wallet_spends) = self.movement_outpoints.entry(target).or_default();
        outpoints.push(chain.utxo());
        *wallet_spends |= movement.account() == &clams_source::movements::MovementAccount::Wallet
            && movement.primary_tag() == "withdrawal";
        self.by_outpoint
            .entry(chain.utxo())
            .or_default()
            .push(position);
        Ok(())
    }

    pub(super) fn movement_points(&self, id: Txid) -> &[OutPoint] {
        self.movement_outpoints
            .get(&id)
            .map_or(&[], |(points, _)| points.as_slice())
    }

    pub(super) fn wallet_spenders(&self) -> impl Iterator<Item = Txid> {
        self.movement_outpoints
            .iter()
            .filter_map(|(txid, (_, spent))| spent.then_some(*txid))
    }

    fn add_target(&mut self, position: usize, target: &str) -> Result<(), ProjectionError> {
        let id = txid(target)?;
        self.by_txid.entry(id).or_default().push(position);
        self.targets.insert(id);
        Ok(())
    }

    #[doc = r" The transactions the funding and closing applications target."]
    pub(super) fn targets(&self) -> impl Iterator<Item = Txid> {
        self.targets.iter().copied()
    }

    #[doc = r" Every transaction the records name: through their transaction, outpoint or spend keys."]
    pub(super) fn named(&self) -> BTreeSet<Txid> {
        self.by_txid
            .keys()
            .chain(self.by_alias.keys())
            .copied()
            .chain(self.wallet_spenders())
            .chain(self.by_outpoint.keys().map(|point| point.txid))
            .chain(self.by_spend.keys().map(|point| point.txid))
            .collect()
    }

    #[doc = r" The positions of the policy records a group with these keys selects, in policy order."]
    pub(super) fn select(&self, keys: &PolicyKeys<'_>) -> BTreeSet<usize> {
        let mut chosen = BTreeSet::from_iter(self.global.iter().copied());
        for script in keys.scripts {
            chosen.extend(self.by_script.get(script).into_iter().flatten().copied());
        }
        for outpoint in keys.outpoints {
            chosen.extend(
                self.by_outpoint
                    .get(outpoint)
                    .into_iter()
                    .flatten()
                    .copied(),
            );
        }
        for outpoint in keys.spent {
            chosen.extend(self.by_spend.get(outpoint).into_iter().flatten().copied());
        }
        for id in keys.txids {
            chosen.extend(self.by_txid.get(id).into_iter().flatten().copied());
        }
        chosen
    }

    #[doc = r" The evidence the chosen records reference."]
    pub(super) fn references(&self, chosen: &BTreeSet<usize>) -> Vec<&ArchiveEvidence> {
        chosen
            .iter()
            .filter_map(|position| self.records.get(*position))
            .flat_map(evidence_references)
            .collect()
    }

    #[doc = r" The positions of the records carrying exactly this evidence identity."]
    pub(super) fn with_evidence(&self, evidence: &ArchiveEvidence) -> &[usize] {
        self.by_evidence.get(evidence).map_or(&[], Vec::as_slice)
    }

    #[doc = r" The positions of the records that travel with every archive record of `txid`."]
    pub(super) fn aliased(&self, txid: &Txid) -> &[usize] {
        self.by_alias.get(txid).map_or(&[], Vec::as_slice)
    }

    #[doc = r" The records at `positions`, in policy order."]
    pub(super) fn records(&self, positions: &BTreeSet<usize>) -> Vec<BitcoinArchiveRecord> {
        positions
            .iter()
            .filter_map(|position| self.records.get(*position).cloned())
            .collect()
    }
}

const MAX_RECORD_BYTES: usize = 4_000_000;

fn channel_txids(input: &ChannelInput) -> Result<Vec<Txid>, ProjectionError> {
    let kind = match input.kind {
        ArchiveChannelKind::ClnPeerChannel => ChannelRecordKind::ClnPeerChannel,
        ArchiveChannelKind::ClnClosedChannel => ChannelRecordKind::ClnClosedChannel,
        ArchiveChannelKind::LndOpenChannel => ChannelRecordKind::LndOpenChannel,
        ArchiveChannelKind::LndClosedChannel => ChannelRecordKind::LndClosedChannel,
    };
    decode_channel_record(&input.payload, kind, MAX_RECORD_BYTES)
        .map(|record| record.transaction_ids())
        .map_err(ProjectionError::invalid_because(
            "a channel record does not decode; resync the connection",
        ))
}

#[doc = r" The transactions an LND channel row names: the funding of an open channel, every transaction"]
#[doc = r" of a closed one."]
fn support_txids(input: &SupportInput) -> Result<Vec<Txid>, ProjectionError> {
    let record = input.evidence.record.as_str();
    if let Some(text) = record.strip_prefix("lnd-open-channel:") {
        return Ok(vec![channel_outpoint(text)?.txid]);
    }
    let Some(text) = record.strip_prefix("lnd-closed-channel:") else {
        return Ok(Vec::new());
    };
    let funding = channel_outpoint(text)?;
    let channel = decode_lnd_closed_channel_record(&input.payload, MAX_RECORD_BYTES).map_err(
        ProjectionError::invalid_because(
            "a closed channel record does not decode; resync the connection",
        ),
    )?;
    if channel.funding_outpoint() != funding {
        return Err(invalid(
            "a closed channel record names a different funding outpoint; resync the connection",
        ));
    }
    Ok(channel.transaction_ids())
}

fn channel_outpoint(text: &str) -> Result<OutPoint, ProjectionError> {
    let outpoint: OutPoint = text.parse().map_err(ProjectionError::invalid_because(
        "a channel record names an invalid funding outpoint; resync the connection",
    ))?;
    if outpoint.is_null() || outpoint.to_string() != text {
        return Err(invalid(
            "a channel record names a non-canonical funding outpoint; resync the connection",
        ));
    }
    Ok(outpoint)
}

fn movement(
    input: &ChainMovementInput,
) -> Result<clams_source::movements::NativeMovementRecord, ProjectionError> {
    decode_cln_movement_record(&input.payload, MovementKind::Chain, MAX_RECORD_BYTES).map_err(
        ProjectionError::invalid_because(
            "a chain movement record does not decode; resync the connection",
        ),
    )
}

fn txid(value: &str) -> Result<Txid, ProjectionError> {
    value.parse().map_err(ProjectionError::invalid_because(
        "connection policy names a non-canonical transaction id",
    ))
}

fn point(value: &ArchiveOutPoint) -> Result<OutPoint, ProjectionError> {
    Ok(OutPoint::new(txid(&value.txid)?, value.vout))
}

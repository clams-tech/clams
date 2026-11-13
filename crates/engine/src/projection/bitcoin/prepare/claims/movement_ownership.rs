#![doc = " Exact node-relative ownership facts carried by retained CLN chain movements."]

use bitcoin::{Network, Transaction, TxOut, Txid};
use clams_bitcoin::archive::{
    ArchiveOwnershipTarget, BitcoinArchiveRecord, ChainMovementInput, OwnershipInput,
};
use clams_bitcoin::{OwnershipAssertion, OwnershipClaim, OwnershipTarget, SpentOutputRecord};
use clams_core::bitcoin::{InputPurposeClaim, OutputPurposeClaim};
use clams_journal::bitcoin::{InputPurpose, OutputPurpose, SpecializedPurpose};
use clams_source::movements::{
    MovementAccount, MovementKind, NativeMovementRecord, decode_cln_movement_record,
};
use std::collections::{BTreeMap, BTreeSet};

use super::super::{display, evidence, outpoint};

type Observation = clams_core::transaction::TransactionObservationAudit;

pub(super) struct NativePurposeClaims {
    pub inputs: Vec<InputPurposeClaim>,
    pub outputs: Vec<OutputPurposeClaim>,
    pub complete_spends: BTreeSet<bitcoin::OutPoint>,
}

#[doc = " A retained CLN chain movement beside what its record decoded to."]
type Decoded<'a> = (&'a ChainMovementInput, Result<NativeMovementRecord, String>);

#[doc = " The group's retained CLN chain movements, decoded on first use and reused for every transaction of the"]
#[doc = " group. Each keeps its own decode result, so a failure surfaces where the movement is reached."]
#[derive(Default)]
pub(in super::super) struct ChainMovements<'a> {
    decoded: Option<Vec<Decoded<'a>>>,
}

impl<'a> ChainMovements<'a> {
    fn of(&mut self, records: &'a [BitcoinArchiveRecord]) -> &[Decoded<'a>] {
        self.decoded.get_or_insert_with(|| {
            records
                .iter()
                .filter_map(|record| match record {
                    BitcoinArchiveRecord::ChainMovement(movement) => Some((
                        movement,
                        decode_cln_movement_record(
                            &movement.payload,
                            MovementKind::Chain,
                            movement.payload.bytes.len(),
                        )
                        .map_err(display),
                    )),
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
                    | BitcoinArchiveRecord::FundingApplication(_)
                    | BitcoinArchiveRecord::ClosingApplication(_) => None,
                })
                .collect()
        })
    }
}

pub(super) fn fund_claims(
    records: &[BitcoinArchiveRecord],
    network: Network,
    transactions: &Transactions<'_>,
) -> Result<Vec<OwnershipClaim>, String> {
    let mut claims = Vec::new();
    for record in records {
        let BitcoinArchiveRecord::Ownership(input) = record else {
            continue;
        };
        if !is_cln_fund_output(input) {
            continue;
        }
        if !input.owned {
            return Err("CLN listfunds output cannot assert negative ownership".into());
        }
        let ArchiveOwnershipTarget::OutPoint(point) = &input.target else {
            return Err("CLN listfunds output does not name an outpoint".into());
        };
        let target = outpoint(point)?;
        if transactions
            .output(target, "CLN listfunds names a missing consensus output")?
            .is_none()
        {
            continue;
        }
        claims.push(OwnershipClaim::new(
            network,
            OwnershipTarget::OutPoint(target),
            evidence(&input.evidence)?,
            OwnershipAssertion::Owned,
        ));
    }
    Ok(claims)
}

fn is_cln_fund_output(input: &OwnershipInput) -> bool {
    crate::connections::core_ln::is_native_wallet_source(&input.evidence.source)
        && input.evidence.record.starts_with("output:")
}

pub(super) fn claims(
    records: &[BitcoinArchiveRecord],
    network: Network,
    transactions: &Transactions<'_>,
) -> Result<Vec<OwnershipClaim>, String> {
    let mut result = Vec::new();
    for record in records {
        let BitcoinArchiveRecord::ChainMovement(movement) = record else {
            continue;
        };
        let decoded = decode_cln_movement_record(
            &movement.payload,
            MovementKind::Chain,
            movement.payload.bytes.len(),
        )
        .map_err(display)?;
        let chain = decoded
            .chain()
            .ok_or("retained CLN chain movement lacks chain facts")?;
        let assertion = match decoded.account() {
            MovementAccount::Wallet => OwnershipAssertion::Owned,
            MovementAccount::External
                if decoded.primary_tag() == "deposit"
                    && chain.originating_account() == Some(&MovementAccount::Wallet) =>
            {
                OwnershipAssertion::NotOwned
            }
            MovementAccount::External
            | MovementAccount::Channel(_)
            | MovementAccount::Unknown(_) => continue,
        };
        let point = chain.utxo();
        if transactions
            .find(chain.spending_txid().unwrap_or(point.txid))
            .is_none()
            || transactions
                .output(
                    point,
                    "CLN chain movement names a missing transaction output",
                )?
                .is_none()
        {
            continue;
        }
        result.push(OwnershipClaim::new(
            network,
            OwnershipTarget::OutPoint(point),
            evidence(&movement.evidence)?,
            assertion,
        ));
    }
    Ok(result)
}

pub(super) fn purposes<'a>(
    records: &'a [BitcoinArchiveRecord],
    movements: &mut ChainMovements<'a>,
    txid: Txid,
) -> Result<NativePurposeClaims, String> {
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    let mut complete_spends = BTreeSet::new();
    for (movement, decoded) in movements.of(records) {
        let decoded = decoded.as_ref().map_err(Clone::clone)?;
        let chain = decoded
            .chain()
            .ok_or("retained CLN chain movement lacks chain facts")?;
        match decoded.primary_tag() {
            "withdrawal" if chain.spending_txid() == Some(txid) => {
                inputs.push(InputPurposeClaim::new(
                    chain.utxo(),
                    InputPurpose::Ordinary,
                    evidence(&movement.evidence)?,
                ));
                complete_spends.insert(chain.utxo());
            }
            "deposit" if chain.utxo().txid == txid && chain.spending_txid().is_none() => {
                if let Some(purpose) = deposit_purpose(decoded, chain) {
                    outputs.push(OutputPurposeClaim::new(
                        chain.utxo().vout,
                        purpose,
                        evidence(&movement.evidence)?,
                    ));
                }
            }
            "channel_open" if chain.utxo().txid == txid => {
                outputs.push(OutputPurposeClaim::new(
                    chain.utxo().vout,
                    channel_open_purpose(decoded)?,
                    evidence(&movement.evidence)?,
                ));
            }
            _ => {}
        }
    }
    Ok(NativePurposeClaims {
        inputs,
        outputs,
        complete_spends,
    })
}

#[doc = " The channel-funding purpose the node reports for its channel opening."]
fn channel_open_purpose(
    decoded: &clams_source::movements::NativeMovementRecord,
) -> Result<OutputPurpose, String> {
    if !matches!(decoded.account(), MovementAccount::Channel(_)) {
        return Err("CLN channel opening is not a channel account movement".into());
    }
    Ok(OutputPurpose::Specialized(
        SpecializedPurpose::ChannelFunding,
    ))
}

#[doc = " The ordinary purpose of a wallet deposit or of an external deposit the"]
#[doc = " wallet funded; other deposits carry no purpose."]
fn deposit_purpose(
    decoded: &clams_source::movements::NativeMovementRecord,
    chain: &clams_source::movements::NativeChainMovement,
) -> Option<OutputPurpose> {
    let wallet_funded = match decoded.account() {
        MovementAccount::Wallet => true,
        MovementAccount::External => chain.originating_account() == Some(&MovementAccount::Wallet),
        MovementAccount::Channel(_) | MovementAccount::Unknown(_) => false,
    };
    wallet_funded.then_some(OutputPurpose::Ordinary)
}

#[doc = " The group's full transactions by txid, current observations ahead of previous ones, and its"]
#[doc = " source-reported spent outputs."]
pub(super) struct Transactions<'a> {
    named: BTreeMap<Txid, &'a Transaction>,
    spent: &'a [SpentOutputRecord],
}

impl<'a> Transactions<'a> {
    pub(super) fn new(
        observations: &'a [Observation],
        previous: &'a [Observation],
        spent: &'a [SpentOutputRecord],
    ) -> Self {
        let mut named = BTreeMap::new();
        for observation in observations.iter().chain(previous) {
            named
                .entry(observation.transaction.compute_txid())
                .or_insert(&observation.transaction);
        }
        Self { named, spent }
    }

    fn find(&self, txid: Txid) -> Option<&'a Transaction> {
        self.named.get(&txid).copied()
    }

    fn output(
        &self,
        point: bitcoin::OutPoint,
        missing: &'static str,
    ) -> Result<Option<&'a TxOut>, String> {
        if let Some(parent) = self.find(point.txid) {
            let index = usize::try_from(point.vout).map_err(display)?;
            return parent
                .output
                .get(index)
                .map(Some)
                .ok_or_else(|| missing.into());
        }
        Ok(self
            .spent
            .iter()
            .find(|record| record.outpoint() == point)
            .map(SpentOutputRecord::output))
    }
}

#![doc = "Prepares one authorized Liquid transaction from mapped and retained evidence."]
use super::{
    LiquidCsvError, LiquidCsvRequest,
    evidence::{Evidence, archive_id, inputs},
    row::{Facts, Observed, Row, transaction},
    wallet::Wallet,
};
use crate::EngineRead;
use clams_storage_sqlite::{LiquidHeader, LiquidOpenedOutput};
use elements::{OutPoint, Transaction, Txid, hashes::Hash as _};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MISSING_FACTS: &str = "Liquid transaction bytes and confirmed block height, hash and time are required; map the missing facts, sync the wallet, or hydrate through Liquid Esplora";
pub(super) const NO_OWNERSHIP: &str = "the mapped Liquid transaction does not yet establish an input or output owned by this descriptor";
pub(super) struct Native {
    pub(super) txid: Txid,
    pub(super) header: LiquidHeader,
    pub(super) bytes: Vec<u8>,
    pub(super) opened: Vec<LiquidOpenedOutput>,
    pub(super) parents: BTreeMap<Txid, Vec<u8>>,
    pub(super) unknown: bool,
}

struct NativeValues {
    parents: BTreeMap<Txid, Vec<u8>>,
    opened: Vec<LiquidOpenedOutput>,
    unknown: bool,
}

pub(super) struct Inputs<'a, 'book> {
    read: &'a EngineRead<'book>,
    pub(super) network: String,
    scripts: BTreeSet<Vec<u8>>,
    evidence: &'a Evidence,
}

impl<'a, 'book> Inputs<'a, 'book> {
    pub(super) fn new_native_evidence(&self, native: &Native) -> Result<bool, LiquidCsvError> {
        for value in &native.opened {
            let existing =
                self.read
                    .view()
                    .liquid_opened_output(&self.network, value.txid, value.vout)?;
            if existing.as_ref() != Some(value) {
                return Ok(true);
            }
        }
        for txid in native.parents.keys() {
            if self
                .read
                .view()
                .liquid_archive_transaction(&self.network, txid.to_byte_array())?
                .is_none()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn new(
        read: &'a EngineRead<'book>,
        request: &LiquidCsvRequest<'_>,
        wallet: &Wallet,
        evidence: &'a Evidence,
    ) -> Result<Self, LiquidCsvError> {
        Ok(Self {
            read,
            network: request.network.to_string(),
            scripts: wallet
                .settings
                .derived_scripts()?
                .into_iter()
                .map(|item| item.script.into_bytes())
                .collect(),
            evidence,
        })
    }

    pub(super) fn candidate(&self, row: &Row) -> Result<Result<Native, String>, LiquidCsvError> {
        let (Some(txid), Ok(facts)) = (row.txid, &row.facts) else {
            return Ok(Err(row
                .facts
                .as_ref()
                .err()
                .map_or_else(|| MISSING_FACTS.to_owned(), String::clone)));
        };
        let Some(bytes) = facts
            .consensus
            .as_ref()
            .or_else(|| self.evidence.bodies.get(&txid))
        else {
            return Ok(Err(MISSING_FACTS.to_owned()));
        };
        let Some(header) = facts
            .confirmation()
            .or_else(|| self.evidence.confirmations.get(&txid).cloned())
        else {
            return Ok(Err(MISSING_FACTS.to_owned()));
        };
        match self.prepare_facts(txid, bytes, facts) {
            Ok(Ok(values)) => Ok(Ok(Native {
                txid,
                bytes: bytes.clone(),
                header,
                parents: values.parents,
                opened: values.opened,
                unknown: values.unknown,
            })),
            Ok(Err(reason)) => Ok(Err(reason)),
            Err(error) => Err(error),
        }
    }

    fn prepare_facts(
        &self,
        txid: Txid,
        bytes: &[u8],
        facts: &Facts,
    ) -> Result<Result<NativeValues, String>, LiquidCsvError> {
        let tx = match transaction(bytes) {
            Ok(tx) => tx,
            Err(reason) => return Ok(Err(reason)),
        };
        let parents = match self.parents(&tx, facts) {
            Ok(parents) => parents,
            Err(reason) => return Ok(Err(reason)),
        };
        let mut opened = match opened_claims(txid, &tx, &parents, facts) {
            Ok(outputs) => outputs,
            Err(reason) => return Ok(Err(reason)),
        };
        for (point, claim) in &mut opened {
            if let Some(retained) = self.retained(*point)?.filter(|value| value.wallet_opened) {
                *claim = retained;
            }
        }
        let (owned, unknown, wallet_opened) = self.wallet_values(txid, &tx, &parents, &opened)?;
        if !owned {
            return Ok(Err(NO_OWNERSHIP.into()));
        }
        opened.extend(wallet_opened);
        Ok(Ok(NativeValues {
            parents,
            opened: opened.into_values().collect(),
            unknown,
        }))
    }

    fn parents(&self, tx: &Transaction, facts: &Facts) -> Result<BTreeMap<Txid, Vec<u8>>, String> {
        let targets: BTreeSet<_> = inputs(tx).map(|point| point.txid).collect();
        let mut parents = BTreeMap::new();
        for consensus in &facts.parents {
            let id = transaction(consensus)?.txid();
            if !targets.contains(&id) || parents.insert(id, consensus.clone()).is_some() {
                return Err(
                    "parent_transactions must identify distinct ordinary Liquid input transactions"
                        .into(),
                );
            }
        }
        for id in targets {
            if let Some(bytes) = self.evidence.bodies.get(&id) {
                parents.entry(id).or_insert_with(|| bytes.clone());
            }
        }
        Ok(parents)
    }

    fn wallet_values(
        &self,
        txid: Txid,
        tx: &Transaction,
        parents: &BTreeMap<Txid, Vec<u8>>,
        supplied: &BTreeMap<OutPoint, LiquidOpenedOutput>,
    ) -> Result<(bool, bool, BTreeMap<OutPoint, LiquidOpenedOutput>), LiquidCsvError> {
        let mut owned = false;
        let mut unknown = false;
        let mut discovered = BTreeMap::new();
        for (vout, output) in tx.output.iter().enumerate() {
            let vout = u32::try_from(vout).map_err(LiquidCsvError::hydrate)?;
            let point = OutPoint::new(txid, vout);
            if self.scripts.contains(output.script_pubkey.as_bytes()) {
                owned = true;
                unknown |= self.unknown_value(point, output, supplied, &mut discovered)?;
            }
        }
        for point in inputs(tx) {
            let tx = parents
                .get(&point.txid)
                .map(Vec::as_slice)
                .map(super::evidence::archive_transaction)
                .transpose()?;
            let index = usize::try_from(point.vout).map_err(LiquidCsvError::hydrate)?;
            if let Some(output) = tx.as_ref().and_then(|tx| tx.output.get(index)) {
                if self.scripts.contains(output.script_pubkey.as_bytes()) {
                    owned = true;
                    unknown |= self.unknown_value(point, output, supplied, &mut discovered)?;
                }
            } else if let Some(output) = supplied
                .get(&point)
                .cloned()
                .map_or_else(|| self.retained(point), |value| Ok(Some(value)))?
                && self.scripts.contains(&output.script)
            {
                owned = true;
            }
        }
        Ok((owned, unknown, discovered))
    }

    fn retained(
        &self,
        point: OutPoint,
    ) -> Result<Option<LiquidOpenedOutput>, clams_storage_sqlite::api::StorageError> {
        self.read
            .view()
            .liquid_opened_output(&self.network, archive_id(point.txid), point.vout)
    }

    fn unknown_value(
        &self,
        point: OutPoint,
        output: &elements::TxOut,
        supplied: &BTreeMap<OutPoint, LiquidOpenedOutput>,
        discovered: &mut BTreeMap<OutPoint, LiquidOpenedOutput>,
    ) -> Result<bool, LiquidCsvError> {
        if output.asset.explicit().is_some() && output.value.explicit().is_some() {
            return Ok(false);
        }
        if let Some(opened) = self.evidence.opened.get(&point) {
            discovered.insert(point, opened.clone());
            return Ok(false);
        }
        Ok(!supplied.contains_key(&point) && self.retained(point)?.is_none())
    }
}

fn opened_claims(
    txid: Txid,
    tx: &Transaction,
    parents: &BTreeMap<Txid, Vec<u8>>,
    facts: &Facts,
) -> Result<BTreeMap<OutPoint, LiquidOpenedOutput>, String> {
    let inputs: BTreeSet<_> = inputs(tx).collect();
    let mut opened = BTreeMap::new();
    for value in &facts.outputs {
        let point = value.point(Some(txid))?;
        if point.txid != txid {
            return Err("Liquid outputs must identify this row's transaction".into());
        }
        add_opened(&mut opened, point, value, Some(tx))?;
    }
    for value in &facts.prevouts {
        let point = value.point(None)?;
        if !inputs.contains(&point) {
            return Err(
                "Liquid prevouts must identify an ordinary input of this row's transaction".into(),
            );
        }
        let parent = parents
            .get(&point.txid)
            .map(|consensus| transaction(consensus))
            .transpose()?;
        add_opened(&mut opened, point, value, parent.as_ref())?;
    }
    Ok(opened)
}

fn add_opened(
    opened: &mut BTreeMap<OutPoint, LiquidOpenedOutput>,
    point: OutPoint,
    value: &Observed,
    tx: Option<&Transaction>,
) -> Result<(), String> {
    let script = if let Some(tx) = tx {
        let index = usize::try_from(point.vout)
            .map_err(|error| format!("invalid Liquid output index: {error}"))?;
        let output = tx
            .output
            .get(index)
            .ok_or("Liquid observed output index exceeds the transaction output count")?;
        if output
            .asset
            .explicit()
            .is_some_and(|asset| asset != value.asset_id)
        {
            return Err("mapped Liquid asset differs from the explicit transaction asset".into());
        }
        if output
            .value
            .explicit()
            .is_some_and(|atoms| atoms != value.value)
        {
            return Err("mapped Liquid amount differs from the explicit transaction amount".into());
        }
        &output.script_pubkey
    } else {
        &value.script_pubkey
    };
    let claim = LiquidOpenedOutput {
        txid: archive_id(point.txid),
        vout: point.vout,
        wallet_opened: false,
        asset: value.asset_id.into_inner().to_byte_array(),
        value: value.value,
        script: script.as_bytes().to_vec(),
    };
    if opened.insert(point, claim).is_some() {
        return Err("liquid observed outputs must identify distinct outpoints".into());
    }
    Ok(())
}

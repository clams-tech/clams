#![doc = "Resolves mapped Bitcoin transactions and their inputs from the wallet and selected provider."]

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Amount, OutPoint, ScriptBuf, Transaction, TxOut, Txid, consensus::deserialize};
use clams_journal::statement::{StatementBitcoinInput, StatementBitcoinTransaction};
use clams_storage_sqlite::{ChainHeader, SqliteStorage};

use super::{
    OnchainCsvError, OnchainCsvRequest,
    plan::{Group, MISSING_INPUTS, UNCONFIRMED},
    row::Facts,
    wallet::Wallet,
};
use crate::{
    EngineRead,
    connections::{
        chain_sync::Found,
        lnd::chain_fill::{fetch_parents, lookup},
        onchain_source::{OnchainClient, ResolvedOnchainSource, open_onchain_source_client},
    },
};

const MAX_RESPONSE_BYTES: usize = clams_journal::statement::MAX_STATEMENT_ORIGINAL_BYTES;

type Inputs = Vec<(OutPoint, Option<TxOut>)>;

pub(super) struct Candidate {
    pub(super) found: Found,
    inputs: Result<Inputs, String>,
    stored_block: Option<(u32, [u8; 32], u32)>,
}

impl Candidate {
    pub(super) fn confirmation_changed(&self, correction: Option<clams_ledger::Revision>) -> bool {
        let proposed = self
            .found
            .block
            .as_ref()
            .map(|block| (block.height, block.hash, block.time));
        if correction.is_some() {
            self.stored_block != proposed
        } else {
            self.stored_block.map(|block| block.0) != proposed.map(|block| block.0)
        }
    }

    pub(super) fn transaction(&self) -> Result<StatementBitcoinTransaction, &str> {
        self.found.block.as_ref().ok_or(UNCONFIRMED)?;
        let inputs = self
            .inputs
            .as_ref()
            .map_err(String::as_str)?
            .iter()
            .map(|(outpoint, output)| {
                Ok(StatementBitcoinInput {
                    outpoint: *outpoint,
                    output: output.clone().ok_or(MISSING_INPUTS)?,
                })
            })
            .collect::<Result<_, &str>>()?;
        Ok(StatementBitcoinTransaction {
            txid: self.found.txid,
            inputs,
        })
    }

    pub(super) fn prevouts(&self) -> impl Iterator<Item = (String, u64)> {
        self.inputs.iter().flatten().filter_map(|(point, output)| {
            Some((point.to_string(), output.as_ref()?.value.to_sat()))
        })
    }
}

pub(super) fn available(
    read: &EngineRead<'_>,
    request: &OnchainCsvRequest<'_>,
    index: &BTreeMap<Txid, Group<'_>>,
    wallet: &Wallet,
) -> Result<BTreeMap<Txid, Candidate>, OnchainCsvError> {
    let store = &read.engine().store;
    let mut local = BTreeMap::new();
    let mut missing = Vec::new();
    let mut rows = Vec::new();
    for (&txid, group) in index.iter().filter(|(_, group)| !group.conflicting) {
        let Ok(facts) = &group.first.facts else {
            continue;
        };
        let held =
            store.connection_chain_transaction(request.connection_id, request.network, txid)?;
        let stored_block = held.as_ref().and_then(|entry| {
            entry
                .block
                .as_ref()
                .map(|block| (entry.height, block.hash, block.time))
        });
        rows.push((txid, facts, stored_block));
        let found = facts.found(txid).or_else(|| held.map(retained));
        if found.as_ref().is_none_or(|item| item.block.is_none()) {
            missing.push(txid);
        }
        if let Some(found) = found {
            local.insert(txid, found);
        }
    }
    let mut client = None;
    if !missing.is_empty()
        && let Some(source) = &wallet.source
    {
        let opened = open(read, source)?;
        for item in
            lookup(&opened, MAX_RESPONSE_BYTES, &missing).map_err(OnchainCsvError::hydrate)?
        {
            local.insert(item.txid, item);
        }
        client = Some(opened);
    }
    let mut candidates = BTreeMap::new();
    for (txid, facts, stored_block) in rows {
        let Some(found) = local.remove(&txid) else {
            continue;
        };
        let inputs = inputs(store, request, &found, facts)?;
        candidates.insert(
            txid,
            Candidate {
                found,
                inputs,
                stored_block,
            },
        );
    }
    if let Some(source) = &wallet.source {
        fill_missing(&mut candidates, || {
            client.map_or_else(|| open(read, source), Ok)
        })?;
    }
    Ok(candidates)
}

fn open(
    read: &EngineRead<'_>,
    source: &ResolvedOnchainSource,
) -> Result<OnchainClient, OnchainCsvError> {
    let proxy = read.settings()?.tor_proxy;
    open_onchain_source_client(source, MAX_RESPONSE_BYTES)
        .and_then(|client| client.with_proxy(proxy.as_ref()))
        .map_err(OnchainCsvError::hydrate)
}

fn retained(entry: clams_storage_sqlite::HistoryEntry) -> Found {
    Found {
        txid: entry.txid,
        bytes: entry.bytes,
        block: entry.block.map(|block| ChainHeader {
            height: entry.height,
            hash: block.hash,
            time: block.time,
            header: None,
        }),
        spent: Vec::new(),
    }
}

fn inputs(
    store: &SqliteStorage,
    request: &OnchainCsvRequest<'_>,
    found: &Found,
    facts: &Facts,
) -> Result<Result<Inputs, String>, OnchainCsvError> {
    let decoded: Transaction = deserialize(&found.bytes).map_err(OnchainCsvError::hydrate)?;
    let mapped = match facts.spent(&decoded) {
        Ok(mapped) => mapped,
        Err(reason) => return Ok(Err(reason)),
    };
    let previous = store.statement_bitcoin_transaction(request.connection_id, found.txid)?;
    let mut answers: BTreeMap<_, _> = found.spent.iter().cloned().map(answer).collect();
    answers.extend(
        previous
            .into_iter()
            .flat_map(|tx| tx.inputs)
            .map(|input| (input.outpoint, input.output)),
    );
    answers.extend(mapped.into_iter().map(answer));
    let mut inputs = Vec::new();
    for point in decoded
        .input
        .iter()
        .map(|input| input.previous_output)
        .filter(|point| !point.is_null())
    {
        let answer = match answers.get(&point) {
            Some(answer) => Some(answer.clone()),
            None => active_prevout(store, request, point)?,
        };
        inputs.push((point, answer));
    }
    Ok(Ok(inputs))
}

fn answer(item: clams_storage_sqlite::ChainPrevout) -> (OutPoint, TxOut) {
    (
        OutPoint::new(item.txid, item.vout),
        TxOut {
            value: Amount::from_sat(item.value),
            script_pubkey: ScriptBuf::from_bytes(item.script),
        },
    )
}

pub(super) fn active_prevout(
    store: &SqliteStorage,
    request: &OnchainCsvRequest<'_>,
    point: OutPoint,
) -> Result<Option<TxOut>, OnchainCsvError> {
    let Some(parent) =
        store.connection_chain_transaction(request.connection_id, request.network, point.txid)?
    else {
        return Ok(None);
    };
    if parent.block.is_none() {
        return Ok(None);
    }
    let transaction: Transaction = deserialize(&parent.bytes).map_err(OnchainCsvError::hydrate)?;
    Ok(output(&transaction, point.vout).cloned())
}

fn fill_missing(
    candidates: &mut BTreeMap<Txid, Candidate>,
    client: impl FnOnce() -> Result<OnchainClient, OnchainCsvError>,
) -> Result<(), OnchainCsvError> {
    let needed: BTreeSet<_> = candidates
        .values()
        .filter(|candidate| candidate.found.block.is_some())
        .flat_map(|candidate| &candidate.inputs)
        .flatten()
        .filter_map(|(point, known)| known.is_none().then_some(point.txid))
        .collect();
    let mut parents = BTreeMap::new();
    let mut missing = Vec::new();
    for id in needed {
        if let Some(parent) = candidates.get(&id) {
            parents.insert(
                id,
                deserialize(&parent.found.bytes).map_err(OnchainCsvError::hydrate)?,
            );
        } else {
            missing.push(id);
        }
    }
    if !missing.is_empty() {
        for (id, bytes) in fetch_parents(&client()?, MAX_RESPONSE_BYTES, &missing)
            .map_err(OnchainCsvError::hydrate)?
        {
            parents.insert(id, deserialize(&bytes).map_err(OnchainCsvError::hydrate)?);
        }
    }
    for candidate in candidates.values_mut() {
        if let Ok(inputs) = &mut candidate.inputs {
            for (point, answer) in inputs {
                if answer.is_none()
                    && let Some(parent) = parents.get(&point.txid)
                {
                    *answer = output(parent, point.vout).cloned();
                }
            }
        }
    }
    Ok(())
}

fn output(transaction: &Transaction, vout: u32) -> Option<&TxOut> {
    usize::try_from(vout).map_or(None, |index| transaction.output.get(index))
}

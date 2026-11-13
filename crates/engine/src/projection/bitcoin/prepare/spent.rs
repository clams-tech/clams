#![doc = r" Source-reported spent outputs bound to the spending transactions they describe."]
use super::{display, evidence};
use bitcoin::{Amount, OutPoint, ScriptBuf, Transaction, TxOut, Txid};
use clams_bitcoin::SpentOutputRecord;
use clams_bitcoin::archive::{BitcoinArchiveRecord, SpentOutputsInput};
use clams_core::transaction::TransactionObservationAudit;

#[doc = r" Returns the spent outputs of every retained record whose spender is in the group."]
#[doc = r""]
#[doc = r" A record lists one output per non-null spender input, in input order. A record"]
#[doc = r" whose spending transaction is absent from the group is not used."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns a message when a record's identifiers are invalid or its outpoints"]
#[doc = r" differ from its spending transaction's inputs."]
pub(super) fn spent_outputs(
    records: &[BitcoinArchiveRecord],
    observations: &[TransactionObservationAudit],
    previous: &[TransactionObservationAudit],
) -> Result<Vec<SpentOutputRecord>, String> {
    let mut spent = Vec::new();
    for record in records {
        let BitcoinArchiveRecord::SpentOutputs(input) = record else {
            continue;
        };
        let txid = input.txid.parse::<Txid>().map_err(display)?;
        let Some(spender) = observations
            .iter()
            .chain(previous)
            .find(|observation| observation.transaction.compute_txid() == txid)
        else {
            continue;
        };
        spent.extend(bound_outputs(input, &spender.transaction)?);
    }
    Ok(spent)
}

fn bound_outputs(
    input: &SpentOutputsInput,
    spender: &Transaction,
) -> Result<Vec<SpentOutputRecord>, String> {
    let observed = evidence(&input.evidence)?;
    let mut outpoints = spender
        .input
        .iter()
        .map(|spending| spending.previous_output)
        .filter(|outpoint| !outpoint.is_null());
    let mut bound = Vec::with_capacity(input.outputs.len());
    for output in &input.outputs {
        let outpoint = OutPoint {
            txid: output.outpoint.txid.parse().map_err(display)?,
            vout: output.outpoint.vout,
        };
        if outpoints.next() != Some(outpoint) {
            return Err("spent outputs differ from the spending transaction's inputs".into());
        }
        bound.push(SpentOutputRecord::new(
            outpoint,
            TxOut {
                value: Amount::from_sat(output.value_sats),
                script_pubkey: ScriptBuf::from_bytes(output.script_pubkey.clone()),
            },
            observed.clone(),
        ));
    }
    if outpoints.next().is_some() {
        return Err("spent outputs omit a spending transaction input".into());
    }
    Ok(bound)
}

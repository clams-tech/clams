#![doc = "Previews and applies mapped Liquid rows through a single native checkpoint."]
use super::{
    LiquidCsvError, LiquidCsvRequest, LiquidCsvRowPreview,
    candidate::{Inputs, MISSING_FACTS, NO_OWNERSHIP, Native},
    event_id,
    evidence::{Evidence, archive_id},
    row::Row,
    wallet::Wallet,
};
use crate::{
    EngineRead,
    statement::{
        Original,
        import::{self, ImportPlan},
        pending_corrections, require_all_applied,
    },
};
use clams_journal::statement::{StatementArchive, StatementDisposition, StatementEvent};
use clams_storage_sqlite::{
    ConnectionTransaction, LiquidCheckpoint, LiquidTransaction,
    api::statement::StatementEventChange,
};
use std::collections::BTreeMap;

const CONFIDENTIAL: &str = "an owned confidential Liquid value is unknown; supply opened output evidence or select a Liquid provider with viewing material";
const CONFLICT: &str = "CSV rows make conflicting claims for the same Liquid transaction";

pub(super) fn preview(
    read: &EngineRead<'_>,
    request: &LiquidCsvRequest<'_>,
    rows: &[Row],
    wallet: &Wallet,
    evidence: &Evidence,
) -> Result<Vec<LiquidCsvRowPreview>, LiquidCsvError> {
    let inputs = Inputs::new(read, request, wallet, evidence)?;
    rows.iter()
        .map(|row| {
            let candidate = inputs.candidate(row)?;
            let (height, review) = match candidate {
                Ok(native) => (
                    Some(native.header.height),
                    native.unknown.then(|| CONFIDENTIAL.to_owned()),
                ),
                Err(reason) => (None, Some(reason)),
            };
            Ok(LiquidCsvRowPreview {
                row_number: row.number,
                txid: row.txid,
                transaction_available: row
                    .txid
                    .is_some_and(|txid| evidence.bodies.contains_key(&txid)),
                block_height: height,
                review,
            })
        })
        .collect()
}

pub(super) fn prepare(
    read: &EngineRead<'_>,
    request: &LiquidCsvRequest<'_>,
    archive: StatementArchive,
    (rows, layout_index): (&[Row], usize),
    wallet: &Wallet,
    evidence: &Evidence,
) -> Result<(ImportPlan, LiquidCheckpoint), LiquidCsvError> {
    let inputs = Inputs::new(read, request, wallet, evidence)?;
    let mut checkpoint = LiquidCheckpoint::new(request.connection_id, inputs.network.clone());
    checkpoint.policy_asset = wallet.policy_asset(request.network)?;
    let mut corrections = pending_corrections(request.corrections)
        .map_err(|error| LiquidCsvError::Invalid(error.message()))?;
    let mut events = Vec::new();
    let mut original = Vec::new();
    let identities = identities(request, &archive, rows);
    for row in rows {
        let id = row_identity(request, &archive, row);
        let (first, conflict) = identities.get(&id).ok_or(LiquidCsvError::Invalid(
            "mapped Liquid row identity is missing",
        ))?;
        let candidate = if *conflict {
            Err(CONFLICT.to_owned())
        } else {
            inputs.candidate(row)?
        };
        let review = match &candidate {
            Ok(native) => native.unknown.then(|| CONFIDENTIAL.to_owned()),
            Err(reason) => Some(reason.clone()),
        };
        original.push(import::source_row(
            &Original::Liquid(row.original(review)),
            *conflict,
        )?);
        if first.number != row.number {
            continue;
        }
        let requested = corrections.remove(id.as_str());
        let previous = read.statement_event(&id)?;
        let (disposition, expected_revision) = event(
            request,
            &archive,
            &inputs,
            &mut checkpoint,
            previous.as_ref(),
            requested,
            candidate,
        )?;
        events.push(StatementEventChange {
            expected_revision,
            event: StatementEvent {
                id,
                archive_id: archive.id.clone(),
                row_number: Some(row.number),
                evidence_binding: row.evidence_binding()?,
                disposition,
            },
        });
    }
    require_all_applied(&corrections).map_err(|error| LiquidCsvError::Invalid(error.message()))?;
    Ok((
        ImportPlan {
            layout_index,
            archive,
            original: request.bytes.to_vec(),
            rows: original,
            events,
            now_millis: request.now_millis,
        },
        checkpoint,
    ))
}

fn event(
    request: &LiquidCsvRequest<'_>,
    archive: &StatementArchive,
    inputs: &Inputs<'_, '_>,
    checkpoint: &mut LiquidCheckpoint,
    previous: Option<&clams_journal::statement::StatementEventRecord>,
    requested: Option<clams_ledger::Revision>,
    candidate: Result<Native, String>,
) -> Result<(StatementDisposition, Option<clams_ledger::Revision>), LiquidCsvError> {
    if requested.is_some()
        && candidate.is_err()
        && let Some(old) = previous
        && matches!(&old.event.disposition, StatementDisposition::LiquidChain(_))
    {
        return Err(LiquidCsvError::Invalid(
            "a confirmed Liquid correction must supply confirmed transaction facts",
        ));
    }
    let result = match candidate {
        Ok(native) => {
            let hydration = if let Some(old) = previous
                && requested.is_none()
                && old.event.archive_id == archive.id
                && can_hydrate(request, inputs, &native, &old.event.disposition)?
            {
                Some(old.revision)
            } else {
                None
            };
            let expected = requested.or(hydration);
            let txid = native.txid.to_string();
            if previous.is_none() || expected.is_some() {
                attach(checkpoint, native)?;
            }
            (StatementDisposition::LiquidChain(txid), expected)
        }
        Err(reason) => (StatementDisposition::Review { reason }, requested),
    };
    Ok(result)
}

fn can_hydrate(
    request: &LiquidCsvRequest<'_>,
    inputs: &Inputs<'_, '_>,
    native: &Native,
    disposition: &StatementDisposition,
) -> Result<bool, LiquidCsvError> {
    match disposition {
        StatementDisposition::Review { reason } => {
            Ok(reason == MISSING_FACTS || reason == NO_OWNERSHIP)
        }
        StatementDisposition::LiquidChain(_) if request.hydrate.is_some() => {
            inputs.new_native_evidence(native)
        }
        StatementDisposition::LiquidChain(_)
        | StatementDisposition::Unavailable { .. }
        | StatementDisposition::Onchain(_)
        | StatementDisposition::Endpoint(_)
        | StatementDisposition::Trade(_)
        | StatementDisposition::Movement(_) => Ok(false),
    }
}

fn attach(checkpoint: &mut LiquidCheckpoint, native: Native) -> Result<(), LiquidCsvError> {
    if let Some(header) = checkpoint
        .headers
        .iter()
        .find(|header| header.height == native.header.height)
    {
        if header.hash != native.header.hash || header.time != native.header.time {
            return Err(LiquidCsvError::Invalid(
                "Liquid CSV provides conflicting coordinates at one confirmation height",
            ));
        }
    } else {
        checkpoint.headers.push(native.header.clone());
    }
    checkpoint
        .connection_transactions
        .push(ConnectionTransaction {
            txid: archive_id(native.txid),
            height: native.header.height,
        });
    for (txid, bytes) in native
        .parents
        .into_iter()
        .chain([(native.txid, native.bytes)])
    {
        let txid = archive_id(txid);
        if !checkpoint.transactions.iter().any(|item| item.txid == txid) {
            checkpoint
                .transactions
                .push(LiquidTransaction { txid, bytes });
        }
    }
    for value in native.opened {
        if let Some(existing) = checkpoint
            .opened_outputs
            .iter()
            .find(|output| output.txid == value.txid && output.vout == value.vout)
        {
            if existing != &value {
                return Err(LiquidCsvError::Invalid(
                    "Liquid CSV provides conflicting evidence for one outpoint",
                ));
            }
        } else {
            checkpoint.opened_outputs.push(value);
        }
    }
    Ok(())
}

fn identities<'a>(
    request: &LiquidCsvRequest<'_>,
    archive: &StatementArchive,
    rows: &'a [Row],
) -> BTreeMap<String, (&'a Row, bool)> {
    let mut identities = BTreeMap::new();
    for row in rows {
        identities
            .entry(row_identity(request, archive, row))
            .and_modify(|pair: &mut (&Row, bool)| {
                pair.1 |= pair.0.facts != row.facts;
            })
            .or_insert((row, false));
    }
    identities
}

fn row_identity(request: &LiquidCsvRequest<'_>, archive: &StatementArchive, row: &Row) -> String {
    row.txid.map_or_else(
        || format!("liquid-review:{}:{}", archive.id, row.number),
        |txid| event_id(request.connection_id, archive_id(txid)),
    )
}

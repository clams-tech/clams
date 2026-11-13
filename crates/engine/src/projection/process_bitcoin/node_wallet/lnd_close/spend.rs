#![doc = "Plans a node wallet transaction that spends a reported close resolution."]

use std::collections::BTreeMap;

use bitcoin::{OutPoint, Transaction};
use clams_bitcoin::archive::SupportInput;
use clams_core::node_wallet_lnd::{LndClaimSpendFacts, LndClosedChannel, prepare_lnd_claim_spend};
use clams_journal::bitcoin::Ownership;
use clams_source::{closing::NativeCloseType, transactions::NativeTransactionRecord};

use crate::ProjectionError;

use super::super::common::{
    decode_lnd_transaction, has_wallet_transaction_binding, other_wallet_owns, resolve_group,
    transaction_support,
};
use super::super::opening::node_confirmation;
use super::channels::Closed;
use super::close::{bind_transaction_rows, hydrated_transaction, owned_outputs};
use super::{Bound, Decided, Request};

#[doc = r" Plans a node wallet transaction that spends a reported resolution, or"]
#[doc = r" `None` when it spends none."]
pub(super) fn prepare(
    request: &Request<'_>,
    closed: &[Closed],
) -> Result<Option<Decided>, ProjectionError> {
    let Some(support) = transaction_support(request.group, request.lnd, request.txid_text) else {
        return Ok(None);
    };
    let record = match decode_lnd_transaction(support) {
        Ok(record) => record,
        Err(reason) => {
            return Ok(Some(Decided::Review(
                "invalid_node_transaction",
                serde_json::json!({"source": support.evidence, "reason": reason}),
            )));
        }
    };
    let transaction = record.transaction();
    let channels = closed
        .iter()
        .map(|known| known.channel.clone())
        .collect::<Vec<_>>();
    let mut bound = Bound::new(&support.evidence);
    let breach_outputs = match breach_outputs(request, &channels, transaction, &mut bound)? {
        Ok(outputs) => outputs,
        Err(decided) => return Ok(Some(decided)),
    };
    let spent = closed
        .iter()
        .filter(|known| spends(transaction, &known.channel))
        .collect::<Vec<_>>();
    if spent.is_empty() {
        return Ok(None);
    }
    for known in spent {
        bound.bind(&known.evidence);
    }
    if let Some((code, reason)) = unbound(request, support, &record) {
        return Ok(Some(Decided::Review(
            code,
            serde_json::json!({"source": support.evidence, "reason": reason}),
        )));
    }
    bind_transaction_rows(request, request.txid_text, &mut bound);
    let resolved = match resolve_group(request.group, request.txid_text, request.options) {
        Ok(resolved) => resolved,
        Err(reason) => {
            return Ok(Some(Decided::Review(
                "transaction_evidence_review",
                serde_json::json!({"reason": reason, "source": support.evidence}),
            )));
        }
    };
    let Some(confirmation) = node_confirmation(&record, request.source.connection_id)? else {
        return Ok(Some(Decided::Review(
            "node_confirmation_missing",
            serde_json::json!({"source": support.evidence}),
        )));
    };
    let owner = Ownership::Owned(request.source.connection_id);
    let wallet_inputs = resolved
        .inputs()
        .iter()
        .filter(|input| input.ownership() == owner)
        .filter_map(|input| Some((input.previous_output(), input.amount_sats()?)))
        .collect::<BTreeMap<_, _>>();
    let wallet_outputs = owned_outputs(&resolved, request);
    let decision = prepare_lnd_claim_spend(LndClaimSpendFacts {
        node: request.node()?,
        transaction,
        timestamp: confirmation.transaction_timestamp,
        channels: &channels,
        wallet_inputs: &wallet_inputs,
        breach_outputs: &breach_outputs,
        wallet_outputs: &wallet_outputs,
    })
    .map_err(ProjectionError::invalid_because(
        "LND node-wallet claim spend failed",
    ))?;
    Ok(decision.map(|decision| Decided::Lifecycle(Box::new(decision), bound)))
}

#[doc = r" Consensus outputs of each breach closing transaction this transaction"]
#[doc = r" spends; a breach whose closing transaction did not hydrate stays in review."]
fn breach_outputs(
    request: &Request<'_>,
    channels: &[LndClosedChannel],
    transaction: &Transaction,
    bound: &mut Bound,
) -> Result<Result<BTreeMap<OutPoint, u64>, Decided>, ProjectionError> {
    let mut outputs = BTreeMap::new();
    for channel in channels.iter().filter(|channel| {
        channel.close_type == NativeCloseType::Breach
            && transaction
                .input
                .iter()
                .any(|input| input.previous_output.txid == channel.closing_txid)
    }) {
        let closing = channel.closing_txid.to_string();
        let Some((revoked, revoked_row)) = hydrated_transaction(request.group, &closing)? else {
            return Ok(Err(Decided::Review(
                request.closing_transaction_missing(),
                serde_json::json!({"closing_transaction": closing}),
            )));
        };
        bound.bind(&revoked_row);
        outputs.extend((0_u32..).zip(&revoked.output).map(|(vout, output)| {
            (
                OutPoint::new(channel.closing_txid, vout),
                output.value.to_sat(),
            )
        }));
    }
    Ok(Ok(outputs))
}

#[doc = r" The transaction spends a reported resolution of this channel, or an output"]
#[doc = r" of its breach closing transaction."]
fn spends(transaction: &Transaction, channel: &LndClosedChannel) -> bool {
    transaction.input.iter().any(|input| {
        let point = input.previous_output;
        (channel.close_type == NativeCloseType::Breach && point.txid == channel.closing_txid)
            || channel
                .resolutions
                .iter()
                .any(|resolution| resolution.outpoint == point)
    })
}

#[doc = r" Why a node wallet transaction is not bound to this node alone, as an"]
#[doc = r" opening requires: the wallet source must hold the node's exact raw"]
#[doc = r" transaction, and no other wallet may own an input or output of it."]
fn unbound(
    request: &Request<'_>,
    support: &SupportInput,
    record: &NativeTransactionRecord,
) -> Option<(&'static str, String)> {
    let lnd = request.lnd;
    let wallet = request.source.connection_id;
    if !has_wallet_transaction_binding(
        request.group,
        request.txid,
        &lnd.wallet_source,
        &lnd.provider_source,
        &support.evidence.record,
        wallet,
        record.raw_transaction_bytes(),
    ) {
        return Some((
            "wallet_binding_missing",
            "no exact raw-transaction wallet observation is bound to this LND node".to_owned(),
        ));
    }
    match other_wallet_owns(request.group, wallet, record.transaction()) {
        Ok(false) => None,
        Ok(true) => Some((
            "other_wallet_evidence",
            "another wallet owns an input or output of this transaction".to_owned(),
        )),
        Err(reason) => Some(("transaction_evidence_review", reason)),
    }
}

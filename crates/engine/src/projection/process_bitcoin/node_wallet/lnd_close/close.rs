#![doc = "Plans an LND close from the closing transaction the on-chain source hydrated."]

use std::collections::BTreeSet;

use bitcoin::{OutPoint, Transaction};
use clams_bitcoin::archive::{ArchiveEvidence, BitcoinArchiveRecord};
use clams_core::node_wallet_lnd::{LndCloseFacts, prepare_lnd_close};
use clams_journal::bitcoin::{Ownership, ResolvedBitcoinTransaction};
use clams_source::RecordEncoding;

use crate::{ProjectionError, projection::process_bitcoin::EvidenceGroup};

use super::super::common::resolve_group;
use super::channels::Closed;
use super::{Bound, Decided, Request};

#[doc = r" Plans the close from the closing transaction the user's on-chain source"]
#[doc = r" hydrated; without it the close stays in review, naming whether a source is"]
#[doc = r" attached."]
pub(super) fn prepare(request: &Request<'_>, closed: &Closed) -> Result<Decided, ProjectionError> {
    let Some((transaction, closing)) = hydrated_transaction(request.group, request.txid_text)?
    else {
        return Ok(Decided::Review(
            request.closing_transaction_missing(),
            serde_json::json!({"source": closed.evidence}),
        ));
    };
    let resolved = match resolve_group(request.group, request.txid_text, request.options) {
        Ok(resolved) => resolved,
        Err(reason) => {
            return Ok(Decided::Review(
                "transaction_evidence_review",
                serde_json::json!({"reason": reason, "source": closed.evidence}),
            ));
        }
    };
    let Some(confirmation) = resolved.confirmation() else {
        return Ok(Decided::Review(
            "inclusion_unavailable",
            serde_json::json!({"source": closed.evidence}),
        ));
    };
    let wallet_outputs = owned_outputs(&resolved, request);
    let mut bound = Bound::new(&closed.evidence);
    bound.bind(&closing);
    bind_transaction_rows(request, request.txid_text, &mut bound);
    let wallet_spent = wallet_spent_outputs(request, &mut bound);
    let decision = prepare_lnd_close(LndCloseFacts {
        node: request.node()?,
        transaction: &transaction,
        timestamp: confirmation.timestamp(),
        wallet_outputs: &wallet_outputs,
        wallet_spent: &wallet_spent,
        channel: &closed.channel,
        history: request
            .histories
            .of(request.source.connection_id, closed.channel.funding),
    })
    .map_err(ProjectionError::invalid_because(
        "LND node-wallet close failed",
    ))?;
    Ok(Decided::Lifecycle(Box::new(decision), bound))
}

#[doc = r" The consensus transaction a group retains for `txid`, from the user's"]
#[doc = r" on-chain source or the node wallet, with the row it was read from."]
pub(super) fn hydrated_transaction(
    group: &EvidenceGroup,
    txid: &str,
) -> Result<Option<(Transaction, ArchiveEvidence)>, ProjectionError> {
    group
        .records
        .iter()
        .find_map(|record| {
            let BitcoinArchiveRecord::Transaction(input) = record else {
                return None;
            };
            (input.txid == txid && input.payload.encoding == RecordEncoding::BitcoinConsensus)
                .then_some(input)
        })
        .map(|input| {
            bitcoin::consensus::deserialize::<Transaction>(&input.payload.bytes)
                .map(|transaction| (transaction, input.evidence.clone()))
                .map_err(ProjectionError::invalid_because(
                    "retained closing transaction is invalid",
                ))
        })
        .transpose()
}

#[doc = r" Binds every retained row of transaction `txid` the group holds: each"]
#[doc = r" source's observation of it, not only the one decoded."]
pub(super) fn bind_transaction_rows(request: &Request<'_>, txid: &str, bound: &mut Bound) {
    for record in &request.group.records {
        if let BitcoinArchiveRecord::Transaction(input) = record
            && input.txid == txid
        {
            bound.bind(&input.evidence);
        }
    }
}

#[doc = r" Outputs of this transaction that the node's retained wallet transactions"]
#[doc = r" spend; spenders the node does not report as its own are not counted. They"]
#[doc = r" prove an `UNCLAIMED` commitment sweep and a breach close's justice spends."]
fn wallet_spent_outputs(request: &Request<'_>, bound: &mut Bound) -> BTreeSet<OutPoint> {
    let mut spent = BTreeSet::new();
    for spender in request
        .spenders
        .of(request.source.connection_id, request.txid)
    {
        let before = spent.len();
        spent.extend(
            spender
                .transaction
                .input
                .iter()
                .map(|input| input.previous_output)
                .filter(|point| point.txid == request.txid),
        );
        if spent.len() > before {
            bound.bind(&spender.evidence);
        }
    }
    spent
}

pub(super) fn owned_outputs(
    resolved: &ResolvedBitcoinTransaction,
    request: &Request<'_>,
) -> BTreeSet<OutPoint> {
    resolved
        .outputs()
        .iter()
        .filter(|output| output.ownership() == Ownership::Owned(request.source.connection_id))
        .map(|output| OutPoint::new(request.txid, output.vout()))
        .collect()
}

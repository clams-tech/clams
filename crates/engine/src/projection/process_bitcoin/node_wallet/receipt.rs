#![doc = "Node-wallet external receipt prepared from an LND node's wallet evidence."]

use clams_core::node_wallet::NodeWalletReceipt;
use clams_journal::apply_account_rules;
use clams_ledger::AssetId;
use serde_json::json;

use crate::{ProjectionError, projection::process_bitcoin::EvidenceGroup};

use super::super::Source;
use super::common::{configured_lnd, review_outcome};
use super::{NodeWalletDecision, NodeWalletOutcome};
mod helpers;
use crate::projection::bitcoin::BitcoinArchiveOptions;
pub(in crate::projection::process_bitcoin::node_wallet) use helpers::receipt_rules;
use helpers::{prepare_native_receipt, select_candidate};

#[doc = r" Prepares one opted-in external receipt from the LND node `source`'s exact native"]
#[doc = r" wallet evidence."]
#[doc = r""]
#[doc = r" Missing source bindings, unknown ownership, specialized channel purpose,"]
#[doc = r" pending inclusion, inconsistent node amounts, and spend conflicts all return"]
#[doc = r" a review outcome and suppress generic ordinary postings for this candidate. A"]
#[doc = r" transaction whose value another owned wallet shares is not an external receipt:"]
#[doc = r" the node reports it as its ordinary wallet transaction for ordinary preparation."]
#[doc = r" Unknown spend-set completeness does not stop the receipt because it does not"]
#[doc = r" contradict an explicitly confirmed LND wallet receipt."]
pub(super) fn prepare(
    group: &EvidenceGroup,
    txid: &str,
    source: &Source,
    options: &BitcoinArchiveOptions,
    asset: AssetId,
) -> Result<NodeWalletDecision, ProjectionError> {
    let Some(lnd) = configured_lnd(source) else {
        return Ok(NodeWalletDecision::Nothing);
    };
    let candidate = match select_candidate(group, txid, source, lnd) {
        Ok(Some(candidate)) => candidate,
        Ok(None) => return Ok(NodeWalletDecision::Nothing),
        Err((code, detail)) => {
            return review(code, json!({"txid": txid, "detail": detail}));
        }
    };
    let prepared = match prepare_native_receipt(group, txid, &candidate, options, asset) {
        Ok(Some(prepared)) => prepared,
        Ok(None) => return Ok(NodeWalletDecision::Shared(vec![source.connection_id])),
        Err((code, detail)) => {
            return review(code, json!({"txid": txid, "detail": detail}));
        }
    };
    journalize(
        &prepared.receipt,
        (&prepared.txid, prepared.network),
        options,
    )
    .map(NodeWalletDecision::Outcome)
}

fn review(
    code: &'static str,
    detail: serde_json::Value,
) -> Result<NodeWalletDecision, ProjectionError> {
    review_outcome("ordinary", code, detail).map(NodeWalletDecision::Outcome)
}

fn journalize(
    receipt: &NodeWalletReceipt,
    (txid, network): (&str, bitcoin::Network),
    options: &BitcoinArchiveOptions,
) -> Result<NodeWalletOutcome, ProjectionError> {
    let rules = receipt_rules(receipt.audit().node_wallet(), options).map_err(
        ProjectionError::invalid_because("node-wallet receipt account policy is invalid"),
    )?;
    let journalized = apply_account_rules(receipt.plan(), &rules).map_err(
        ProjectionError::invalid_because("node-wallet receipt journalization failed"),
    )?;
    let origin = crate::projection::bitcoin::outcomes::origin(network, txid)?;
    let journal = journalized.into_envelope(origin);
    let journal_id = journal.id().as_str().to_owned();
    Ok(NodeWalletOutcome {
        kind: "ordinary",
        disposition: "posted",
        journal_ids: vec![journal_id],
        journals: vec![journal],
        review: false,
        related_details: Vec::new(),
    })
}

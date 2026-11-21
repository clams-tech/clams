#![doc = r" Core Lightning openings, receipts, and closes from the node's own records."]

mod detached;
mod facts;
mod lifecycle;
mod opening;

use bitcoin::Txid;
use clams_ledger::AssetId;
use clams_storage_sqlite::api::ConnectionKind;

use crate::projection::{bitcoin::BitcoinArchiveOptions, process_bitcoin::Source};
use crate::{ProjectionError, projection::process_bitcoin::EvidenceGroup};

use super::common::{other_wallet_owns, review_outcome};
use super::posting::{Planned, Poster};
use super::{NodeWalletDecision, NodeWalletOutcome};

pub(super) struct CoreLnRequest<'a> {
    group: &'a EvidenceGroup,
    source: &'a Source,
    #[doc = r" The owned nodes reporting each channel the transaction funds."]
    nodes: &'a super::ChannelNodes,
    txid: Txid,
    txid_text: &'a str,
    options: &'a BitcoinArchiveOptions,
    asset: AssetId,
}

#[doc = r" The node and processing state one Core Lightning decision reads and settles."]
pub(super) struct CoreLnState<'a> {
    pub owner: &'a super::Owner<'a>,
    pub claims: &'a mut super::claims::Claims,
}

pub(super) enum Decided {
    Skipped,
    Planned(Planned),
    Review(&'static str, serde_json::Value),
}

#[doc = r" Prepares a transaction the Core Lightning node `source` reported in its wallet."]
#[doc = r" A movement-only withdrawal may establish a spend absent from listtransactions."]
#[doc = r" Remaining unrecognized transactions keep their ordinary"]
#[doc = r" preparation, which retains stronger chain evidence when it has any. A receipt"]
#[doc = r" whose value another owned wallet shares is not an external receipt: the node"]
#[doc = r" reports it as its ordinary wallet transaction for ordinary preparation."]
pub(super) fn prepare(state: CoreLnState<'_>) -> Result<NodeWalletDecision, ProjectionError> {
    let CoreLnState { owner, claims } = state;
    let super::Owner {
        group,
        txid: txid_text,
        source,
        nodes,
        options,
        asset,
    } = *owner;
    if source.kind != ConnectionKind::CoreLn {
        return Ok(NodeWalletDecision::Nothing);
    }
    let Ok(txid) = txid_text.parse::<Txid>() else {
        return Ok(NodeWalletDecision::Nothing);
    };
    let facts = match facts::collect(group, source, txid, options) {
        Ok(Some(facts)) => facts,
        Ok(None) => return detached::withdrawal(owner, txid, claims),
        Err(reason) => {
            return review_outcome(
                "ordinary",
                "invalid_node_record",
                serde_json::json!({"reason": reason}),
            )
            .map(NodeWalletDecision::Outcome);
        }
    };
    let facts = &facts;
    let request = CoreLnRequest {
        group,
        source,
        nodes,
        txid,
        txid_text,
        options,
        asset,
    };
    let decided = if facts.openings.is_empty() {
        lifecycle::prepare(&request, facts)?
    } else {
        opening::prepare(&request, facts)?
    };
    let Some(decided) = decided else {
        return Ok(NodeWalletDecision::Nothing);
    };
    let kind = if facts.openings.is_empty() {
        "ordinary"
    } else {
        "funding"
    };
    if let Decided::Planned(planned) = &decided
        && planned.kind == "ordinary"
    {
        match other_wallet_owns(group, source.connection_id, &facts.transaction) {
            Ok(true) => return Ok(NodeWalletDecision::Shared(vec![source.connection_id])),
            Ok(false) => {}
            Err(reason) => {
                return review_outcome(
                    "ordinary",
                    "transaction_evidence_review",
                    serde_json::json!({"source": facts.evidence, "reason": reason}),
                )
                .map(NodeWalletDecision::Outcome);
            }
        }
    }
    finish(&request, &facts.evidence, decided, kind, claims).map(NodeWalletDecision::Outcome)
}

fn finish(
    request: &CoreLnRequest<'_>,
    evidence: &clams_bitcoin::archive::ArchiveEvidence,
    decided: Decided,
    review_kind: &'static str,
    claims: &mut super::claims::Claims,
) -> Result<NodeWalletOutcome, ProjectionError> {
    let planned = match decided {
        Decided::Skipped => return Ok(skipped(review_kind)),
        Decided::Review(code, detail) => {
            return review_outcome(review_kind, code, detail);
        }
        Decided::Planned(planned) => planned,
    };
    let poster = Poster {
        source: request.source,
        options: request.options,
        txid_text: request.txid_text,
        evidence,
        sources: std::slice::from_ref(evidence),
    };
    let unresolved_anchor = planned.plans.iter().any(|plan| {
        plan.activity()
            == clams_journal::ActivityKind::Channel(clams_journal::ChannelActivityKind::Anchor)
            && plan
                .postings()
                .iter()
                .any(|leg| leg.account_role() == clams_journal::AccountRole::ChannelCloseClearing)
    });
    let mut outcome = super::posting::post(&poster, claims, planned)?;
    if unresolved_anchor && !outcome.journals.is_empty() {
        outcome.related_details.push(crate::projection::issue_detail::NodeReview {
            code: "anchor_child_allocation_unknown".into(),
            detail: "CLN reports the wallet input to an anchor child. Its records do not identify every child output's owner. The unallocated wallet outflow is in channel-close clearing.".into(),
        });
    }
    Ok(outcome)
}

const fn skipped(kind: &'static str) -> NodeWalletOutcome {
    NodeWalletOutcome {
        kind,
        disposition: "skipped",
        journal_ids: Vec::new(),
        journals: Vec::new(),
        review: false,
        related_details: Vec::new(),
    }
}

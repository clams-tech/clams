#![doc = r" Node-wallet Bitcoin journals from LND and Core Lightning records."]

mod channel_nodes;
mod claims;
mod combine;
mod review_text;
use channel_nodes::ChannelNodes;
pub(super) use claims::Claims;
pub(super) use lnd_close::ArchivedCloses;
mod common;
mod core_ln;
mod lnd_close;
mod opening;
mod posting;
mod receipt;

use clams_ledger::{AssetId, ConnectionId};

use crate::projection::issue_detail::{self, NodeReview, NodeWalletReviews};
use crate::{ProjectionError, projection::process_bitcoin::EvidenceGroup};

use super::Source;
use crate::projection::bitcoin::BitcoinArchiveOptions;

pub(super) struct NodeWalletOutcome {
    pub kind: &'static str,
    pub disposition: &'static str,
    pub journal_ids: Vec<String>,
    pub journals: Vec<clams_journal::JournalEnvelope>,
    pub review: bool,
    pub related_details: Vec<NodeReview>,
}

impl NodeWalletOutcome {
    pub(super) fn into_specialized(
        self,
        network: &str,
        txid: &str,
    ) -> Result<crate::projection::bitcoin::outcomes::SpecializedOutcome, ProjectionError> {
        let mut distinct: Vec<NodeReview> = Vec::new();
        for review in self.related_details {
            if !distinct.contains(&review) {
                distinct.push(review);
            }
        }
        let reason = if distinct.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::to_value(NodeWalletReviews {
                node_reviews: distinct.iter().map(|review| review.code.clone()).collect(),
            })?
        };
        let issues = distinct
            .iter()
            .zip(1_u32..)
            .map(|(review, ordinal)| {
                crate::projection::bitcoin::outcomes::unit_issue(
                    network,
                    txid,
                    false,
                    ordinal,
                    issue_detail::encode(review)?,
                )
            })
            .collect::<Result<Vec<_>, ProjectionError>>()?;
        Ok((
            (
                self.kind,
                self.disposition,
                self.journal_ids,
                self.journals,
                reason,
                self.review,
            ),
            issues,
        ))
    }
}

#[doc = "Requires further lifecycle evidence before an ordinary wallet journal can use a mapped channel transaction."]
pub(super) fn mapped_lifecycle_review(
    network: &str,
    txid: &str,
) -> Result<clams_journal::artifact::UnitIssue, ProjectionError> {
    let review = NodeReview {
        code: "mapped_channel_lifecycle_evidence".to_owned(),
        detail: crate::connections::lightning_csv::LIFECYCLE_REVIEW.to_owned(),
    };
    crate::projection::bitcoin::outcomes::unit_issue(
        network,
        txid,
        false,
        1,
        issue_detail::encode(&review)?,
    )
}

#[doc = r" What the owned nodes report about one transaction."]
pub(super) enum NodeWalletDecision {
    #[doc = r" No node reports the transaction."]
    Nothing,
    #[doc = r" The journals and reviews of every node that reports the transaction."]
    Outcome(NodeWalletOutcome),
    #[doc = r" No node journals the transaction: these nodes report it is an ordinary wallet"]
    #[doc = r" transaction of theirs whose value another owned wallet shares, so its ordinary"]
    #[doc = r" preparation books every wallet's legs in one journal without their fallbacks."]
    Shared(Vec<ConnectionId>),
}

#[doc = r" Prepares a transaction from what each owned node reports about it. Every node"]
#[doc = r" books its own legs with its single-node rules; the legs of one transaction join"]
#[doc = r" into its journals. A transaction no node journals keeps its ordinary preparation."]
pub(super) fn prepare(
    group: &EvidenceGroup,
    (archived, claims): (&ArchivedCloses, &mut Claims),
    txid: &str,
    sources: &[Source],
    (options, asset): (&BitcoinArchiveOptions, AssetId),
) -> Result<NodeWalletDecision, ProjectionError> {
    let nodes = match channel_nodes(group, txid, sources, options) {
        Ok(nodes) => nodes,
        Err(reason) => {
            return common::review_outcome(
                "funding",
                "invalid_channel_record",
                serde_json::json!({"reason": reason}),
            )
            .map(NodeWalletDecision::Outcome);
        }
    };
    let mut outcomes = Vec::new();
    let mut shared = Vec::new();
    for source in sources {
        let owner = Owner {
            group,
            txid,
            source,
            nodes: &nodes,
            options,
            asset,
        };
        match prepare_owner(&owner, (archived, &mut *claims))? {
            NodeWalletDecision::Nothing => {}
            NodeWalletDecision::Outcome(outcome) => outcomes.push(outcome),
            NodeWalletDecision::Shared(nodes) => shared.extend(nodes),
        }
    }
    Ok(match combine::combine(outcomes)? {
        Some(outcome) => NodeWalletDecision::Outcome(outcome),
        None if shared.is_empty() => NodeWalletDecision::Nothing,
        None => NodeWalletDecision::Shared(shared),
    })
}

#[doc = r" The owned nodes reporting each channel this transaction funds, read only when"]
#[doc = r" several nodes could report one."]
fn channel_nodes(
    group: &EvidenceGroup,
    txid: &str,
    sources: &[Source],
    options: &BitcoinArchiveOptions,
) -> Result<ChannelNodes, String> {
    let node_count = sources
        .iter()
        .filter(|source| {
            matches!(
                source.kind,
                clams_storage_sqlite::api::ConnectionKind::Lnd
                    | clams_storage_sqlite::api::ConnectionKind::CoreLn
            )
        })
        .count();
    let Ok(txid) = txid.parse::<bitcoin::Txid>() else {
        return Ok(ChannelNodes::default());
    };
    if node_count > 1 {
        ChannelNodes::collect(group, txid, sources, options)
    } else {
        Ok(ChannelNodes::default())
    }
}

#[doc = r" One owned node's view of one transaction."]
struct Owner<'a> {
    group: &'a EvidenceGroup,
    txid: &'a str,
    source: &'a Source,
    #[doc = r" The owned nodes reporting each channel the transaction funds."]
    nodes: &'a ChannelNodes,
    options: &'a BitcoinArchiveOptions,
    asset: AssetId,
}

#[doc = r" What the one node of `owner` reports about its transaction: its funding, close,"]
#[doc = r" claim spend or receipt."]
fn prepare_owner(
    owner: &Owner<'_>,
    (archived, claims): (&ArchivedCloses, &mut Claims),
) -> Result<NodeWalletDecision, ProjectionError> {
    let Owner {
        group,
        txid,
        source,
        options,
        asset,
        ..
    } = *owner;
    if let Some(outcome) = opening::prepare(owner)? {
        return Ok(NodeWalletDecision::Outcome(outcome));
    }
    if let Some(outcome) = lnd_close::prepare(
        group,
        (archived, &mut *claims),
        txid,
        source,
        (options, asset),
    )? {
        return Ok(NodeWalletDecision::Outcome(outcome));
    }
    match receipt::prepare(group, txid, source, options, asset)? {
        NodeWalletDecision::Nothing => {}
        decision @ (NodeWalletDecision::Outcome(_) | NodeWalletDecision::Shared(_)) => {
            return Ok(decision);
        }
    }
    core_ln::prepare(core_ln::CoreLnState { owner, claims })
}

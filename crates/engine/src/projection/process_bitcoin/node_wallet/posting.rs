#![doc = r" Posts planned node-wallet lifecycle journals and settles their claims."]

use clams_bitcoin::archive::ArchiveEvidence;
use clams_core::node_wallet_claims::NodeWalletClaims;
use clams_journal::{ActivityKind, ChannelActivityKind, JournalPlan, apply_account_rules};

use crate::ProjectionError;
use crate::projection::{bitcoin::BitcoinArchiveOptions, process_bitcoin::Source};

use super::claims::Claims;

use super::NodeWalletOutcome;
use super::common::{network, review_outcome};

#[doc = r" Journals one node decision plans, with the claims they create and spend."]
pub(super) struct Planned {
    pub kind: &'static str,
    pub plans: Vec<JournalPlan>,
    pub claims: NodeWalletClaims,
}

#[doc = r" The reporting node and its evidence."]
pub(super) struct Poster<'a> {
    pub source: &'a Source,
    pub options: &'a BitcoinArchiveOptions,
    pub txid_text: &'a str,
    pub evidence: &'a ArchiveEvidence,
    pub sources: &'a [ArchiveEvidence],
}

#[doc = r" Posts the planned journals once every claim they spend was recognized for"]
#[doc = r" this node, then consumes those claims and recognizes the created ones."]
pub(super) fn post(
    poster: &Poster<'_>,
    claims_state: &mut Claims,
    planned: Planned,
) -> Result<NodeWalletOutcome, ProjectionError> {
    let Planned {
        kind,
        plans,
        claims,
    } = planned;
    let owner = poster.source.connection_id.to_string();
    if let Some(outpoint) = super::claims::unrecognized(claims_state, &claims, &owner) {
        return review_outcome(
            kind,
            "claim_parent_unjournaled",
            serde_json::json!({
                "source": poster.evidence,
                "sources": poster.sources,
                "claim": outpoint,
            }),
        );
    }
    let rules = if kind == "ordinary" {
        super::receipt::receipt_rules(poster.source.connection_id, poster.options).map_err(
            ProjectionError::invalid_because("node-wallet receipt account policy is invalid"),
        )?
    } else {
        super::opening::funding_rules(poster.source, &plans, poster.options)?
    };
    let network = network(poster.source).map_err(ProjectionError::invalid_because(
        "node archive network is invalid",
    ))?;
    let origin = crate::projection::bitcoin::outcomes::origin(network, poster.txid_text)?;
    let journals = plans
        .iter()
        .map(|plan| {
            apply_account_rules(plan, &rules)
                .map(|journalized| journalized.into_envelope(origin.clone()))
                .map_err(ProjectionError::invalid_because(
                    "node-wallet account mapping failed",
                ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let lineage = journals.first().map_or_else(
        || poster.txid_text.to_owned(),
        |journal| journal.id().as_str().to_owned(),
    );
    super::claims::settle(claims_state, &claims, &owner, &lineage)?;
    Ok(NodeWalletOutcome {
        kind,
        disposition: "posted",
        journal_ids: journals
            .iter()
            .map(|journal| journal.id().as_str().to_owned())
            .collect(),
        journals,
        review: false,
        related_details: Vec::new(),
    })
}

#[doc = r" Outcome kind of a planned node-wallet lifecycle journal."]
pub(super) const fn outcome_kind(activity: ActivityKind) -> &'static str {
    match activity {
        ActivityKind::Channel(ChannelActivityKind::Close) => "closing",
        ActivityKind::Channel(_) => "resolution",
        ActivityKind::Bitcoin(_)
        | ActivityKind::Lightning(_)
        | ActivityKind::Managed(_)
        | ActivityKind::Trade
        | ActivityKind::Liquid(_) => "ordinary",
    }
}

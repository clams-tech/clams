#![doc = "Posts or skips the prepared channels of a node-wallet opening."]

use clams_journal::{JournalOrigin, apply_account_rules};

use crate::ProjectionError;

use super::super::super::{NodeWalletOutcome, common::network};
use super::super::helpers::funding_rules;
use super::{OpeningRequest, planning::PreparedChannels};

#[doc = r" The outcome of an opening that books nothing for this node."]
pub(super) const fn skipped_outcome() -> NodeWalletOutcome {
    NodeWalletOutcome {
        kind: "funding",
        disposition: "skipped",
        journal_ids: Vec::new(),
        journals: Vec::new(),
        review: false,
        related_details: Vec::new(),
    }
}

pub(super) fn post_channels(
    request: &OpeningRequest<'_>,
    prepared: &PreparedChannels,
) -> Result<NodeWalletOutcome, ProjectionError> {
    let rules = funding_rules(request.source, &prepared.plans, request.options)?;
    let network = network(request.source).map_err(ProjectionError::invalid_because(
        "LND archive network is invalid",
    ))?;
    let origin = crate::projection::bitcoin::outcomes::origin(network, &request.txid.to_string())?;
    let journals = build_journals(prepared, &rules, &origin)?;
    let journal_ids = journals
        .iter()
        .map(|journal| journal.id().as_str().to_owned())
        .collect();
    Ok(NodeWalletOutcome {
        kind: "funding",
        disposition: "posted",
        journal_ids,
        journals,
        review: false,
        related_details: Vec::new(),
    })
}

fn build_journals(
    prepared: &PreparedChannels,
    rules: &clams_journal::rules::AccountRules,
    origin: &JournalOrigin,
) -> Result<Vec<clams_journal::JournalEnvelope>, ProjectionError> {
    prepared
        .plans
        .iter()
        .map(|plan| {
            apply_account_rules(plan, rules)
                .map(|journalized| journalized.into_envelope(origin.clone()))
                .map_err(ProjectionError::invalid_because(
                    "node-wallet opening account mapping failed",
                ))
        })
        .collect()
}

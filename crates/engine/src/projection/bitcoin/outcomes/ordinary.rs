#![doc = r" Classification of one ordinary on-chain transaction into its journal, nothing or a review issue."]

use super::{BitcoinOutcome, ProjectionError, origin, origin_key, reason, unit_issue};
use crate::projection::bitcoin::BitcoinArchiveOptions;
use crate::projection::issue_detail::SpendIssue;
use clams_core::{
    bitcoin::processing::BitcoinGroupDisposition, transaction::TransactionDisposition,
};
use clams_journal::artifact::UnitIssue;
use clams_journal::{JournalEnvelope, rules::AccountRules};

#[doc = r" What the planner decided for one ordinary transaction."]
pub(super) enum Ordinary {
    Posted(Box<JournalEnvelope>),
    Skipped,
    NeedsReview,
    Failed,
}

#[doc = r" The decision, the reason it did not post and the input spends that hold it for review."]
pub(super) fn classify(
    group: &crate::projection::process_bitcoin::EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
    rules: &AccountRules,
) -> Result<(Ordinary, serde_json::Value, Vec<SpendIssue>), ProjectionError> {
    let (outcome, recipient) =
        match super::super::prepare::process_group(group, txid, options, rules) {
            Ok(outcome) => outcome,
            Err(failure) => {
                return Ok((
                    Ordinary::Failed,
                    serde_json::Value::String(failure),
                    Vec::new(),
                ));
            }
        };
    let (reason, spend_issues) = reason::transaction(&outcome)?;
    let ordinary = match outcome {
        TransactionDisposition::NeedsReview(_) => Ordinary::NeedsReview,
        TransactionDisposition::Ordinary(outcome) => {
            let network = outcome.network();
            match outcome.into_parts().1 {
                BitcoinGroupDisposition::Posted(activity) => {
                    let is_send = matches!(
                        activity.activity(),
                        clams_journal::ActivityKind::Bitcoin(
                            clams_journal::BitcoinActivityKind::Send
                        )
                    );
                    let mut envelope = activity.into_envelope(origin(network, txid)?);
                    if is_send && let Some(address) = recipient {
                        envelope = envelope.with_details(clams_journal::JournalSourceDetails {
                            counterparty_address: Some(address),
                            ..clams_journal::JournalSourceDetails::default()
                        });
                    }
                    Ordinary::Posted(Box::new(envelope))
                }
                BitcoinGroupDisposition::Skipped(_) => Ordinary::Skipped,
                BitcoinGroupDisposition::NeedsReview(_) => Ordinary::NeedsReview,
                BitcoinGroupDisposition::Failed(_) => Ordinary::Failed,
            }
        }
    };
    Ok((ordinary, reason, spend_issues))
}

#[doc = r" The result of planning one ordinary transaction straight from its archive group."]
pub(in crate::projection) enum Planned {
    Posted(Box<JournalEnvelope>),
    Skipped,
    Issue(Box<UnitIssue>),
}

#[doc = r" Plans the ordinary transaction `txid` of `network`: its journal, nothing, or the stable"]
#[doc = r" issue its review or failure raises."]
pub(in crate::projection) fn plan_ordinary(
    network: &str,
    group: &crate::projection::process_bitcoin::EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
    rules: &AccountRules,
) -> Result<Planned, ProjectionError> {
    let (ordinary, reason, spend_issues) = classify(group, txid, options, rules)?;
    let (disposition, failed) = match ordinary {
        Ordinary::Posted(journal) => return Ok(Planned::Posted(journal)),
        Ordinary::Skipped => return Ok(Planned::Skipped),
        Ordinary::NeedsReview => ("needs_review", false),
        Ordinary::Failed => ("failed", true),
    };
    let parsed = network.parse().map_err(ProjectionError::invalid_because(
        "invalid Bitcoin scope network",
    ))?;
    let outcome = BitcoinOutcome {
        txid: Some(txid.to_owned()),
        origin: Some(origin_key(&origin(parsed, txid)?)),
        kind: "ordinary".into(),
        disposition: disposition.into(),
        reason,
        spend_issues,
        journal_ids: Vec::new(),
    };
    Ok(Planned::Issue(Box::new(unit_issue(
        network,
        txid,
        failed,
        0,
        serde_json::to_vec(&outcome)?,
    )?)))
}

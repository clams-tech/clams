#![doc = r" Settles one node-wallet outcome into its journals and stable issues without the archive index."]

use super::{
    BitcoinOutcome, ProjectionError, materialize::SpecializedOutcome, origin, origin_key,
    unit_issue,
};
use clams_journal::JournalEnvelope;
use clams_journal::artifact::UnitIssue;

#[doc = r" What one node-wallet transaction contributes: its journals and the stable issues it raises."]
pub(in crate::projection) struct Settled {
    pub journals: Vec<JournalEnvelope>,
    pub issues: Vec<UnitIssue>,
}

#[doc = r" Turns the node-wallet `outcome` of `txid` on `network` into its journals and issues:"]
#[doc = r" the review (or failure) issue of the outcome itself, then its related issues. When"]
#[doc = r" `related` already captures the review reasons of a non-failed outcome, the wrapper"]
#[doc = r" outcome issue at ordinal 0 is omitted so the transaction is not reported twice."]
pub(in crate::projection) fn settle(
    network: &str,
    txid: &str,
    ((kind, disposition, journal_ids, journals, reason, review), related): SpecializedOutcome,
) -> Result<Settled, ProjectionError> {
    let mut issues = Vec::new();
    if review && (related.is_empty() || disposition == "failed") {
        let outcome_origin = match journals.first() {
            Some(journal) if kind != "funding" => origin_key(journal.origin()),
            Some(_) | None => origin_key(&origin(
                network.parse().map_err(ProjectionError::invalid_because(
                    "invalid Bitcoin scope network",
                ))?,
                txid,
            )?),
        };
        let outcome = BitcoinOutcome {
            txid: Some(txid.to_owned()),
            origin: Some(outcome_origin),
            kind: kind.into(),
            disposition: disposition.into(),
            reason,
            spend_issues: Vec::new(),
            journal_ids,
        };
        issues.push(unit_issue(
            network,
            txid,
            disposition == "failed",
            0,
            serde_json::to_vec(&outcome)?,
        )?);
    }
    issues.extend(related);
    Ok(Settled { journals, issues })
}

#![doc = "Materializes Bitcoin archive outcomes into group results and unit issues."]

use super::super::{BitcoinArchiveOptions, FundingRetainedIdentity, ProjectionError};
use super::reason::reason;
use clams_journal::artifact::UnitIssue;

pub(in crate::projection) type GroupOutcome = (
    &'static str,
    &'static str,
    Vec<String>,
    Vec<clams_journal::JournalEnvelope>,
    serde_json::Value,
    bool,
);
pub(in crate::projection) type SpecializedOutcome = (GroupOutcome, Vec<UnitIssue>);

fn lifecycle_kinds(
    group: &crate::projection::process_bitcoin::EvidenceGroup,
    txid: &str,
) -> [bool; 2] {
    use clams_bitcoin::archive::BitcoinArchiveRecord;
    let mut kinds = [false; 2];
    let [has_funding, has_closing] = &mut kinds;
    for record in &group.records {
        let (kind, target) = match record {
            BitcoinArchiveRecord::FundingApplication(value) => (&mut *has_funding, &value.txid),
            BitcoinArchiveRecord::ClosingApplication(value) => (&mut *has_closing, &value.txid),
            BitcoinArchiveRecord::Scope(_)
            | BitcoinArchiveRecord::NativeTransaction(_)
            | BitcoinArchiveRecord::Transaction(_)
            | BitcoinArchiveRecord::PreviousTransaction(_)
            | BitcoinArchiveRecord::SpentOutputs(_)
            | BitcoinArchiveRecord::Ownership(_)
            | BitcoinArchiveRecord::Purpose(_)
            | BitcoinArchiveRecord::Confirmation(_)
            | BitcoinArchiveRecord::Channel(_)
            | BitcoinArchiveRecord::ChannelCoverage(_)
            | BitcoinArchiveRecord::SpendSet(_)
            | BitcoinArchiveRecord::Support(_)
            | BitcoinArchiveRecord::ChainMovement(_) => continue,
        };
        *kind |= super::super::records::targets_txid(target, txid);
    }
    kinds
}

#[doc = r" The outcome of a transaction a funding or closing application targets, or `None` when none does."]
#[doc = r" Both kinds at once is a routing review."]
pub(in crate::projection) fn lifecycle_outcome(
    group: &crate::projection::process_bitcoin::EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
    (scope, funding_identity): (
        &clams_bitcoin::archive::BitcoinArchiveScope,
        Option<&FundingRetainedIdentity>,
    ),
) -> Result<Option<GroupOutcome>, ProjectionError> {
    let [has_funding, has_closing] = lifecycle_kinds(group, txid);
    Ok(Some(if has_funding && has_closing {
        (
            "closing",
            "needs_review",
            Vec::new(),
            Vec::new(),
            reason(
                &crate::projection::issue_detail::LifecycleRoutingReview::MultipleLifecycleApplications,
            )?,
            true,
        )
    } else if has_closing {
        super::closing::closing_outcome(group, txid, options, scope)?
    } else if has_funding {
        super::funding::funding_outcome(group, txid, options, funding_identity, scope)?
    } else {
        return Ok(None);
    }))
}

#![doc = r" Direct funding materialization."]
use super::super::{BitcoinArchiveOptions, FundingRetainedIdentity, ProjectionError, records};
use super::{
    lifecycle,
    lifecycle::{Settled, settle},
    materialize::GroupOutcome,
    reason::reason,
};
use clams_core::funding::FundingPreparationDisposition;

pub(super) fn funding_outcome(
    group: &crate::projection::process_bitcoin::EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
    funding_identity: Option<&FundingRetainedIdentity>,
    scope: &clams_bitcoin::archive::BitcoinArchiveScope,
) -> Result<GroupOutcome, ProjectionError> {
    let application = group
        .records
        .iter()
        .filter_map(records::funding_application)
        .find(|value| records::targets_txid(&value.txid, txid));
    let Some(application) = application else {
        return Err(ProjectionError::InvalidRequest(
            "funding application is missing",
        ));
    };
    if let Err(error) = super::super::model::check_funding_identity(funding_identity, application) {
        return Ok(funding_failure(error));
    }
    if !application.claims.is_empty() {
        return Ok((
            "funding",
            "needs_review",
            Vec::new(),
            Vec::new(),
            reason(
                &crate::projection::issue_detail::LifecycleRoutingReview::FundingClaimParentNotRetained,
            )?,
            true,
        ));
    }
    let result = super::super::prepare::funding::prepare_with_claims(group, txid, options);
    prepared_outcome(result, group, scope, options)
}

fn prepared_outcome(
    result: Result<clams_core::funding::FundingPreparationDisposition, String>,
    group: &crate::projection::process_bitcoin::EvidenceGroup,
    scope: &clams_bitcoin::archive::BitcoinArchiveScope,
    options: &BitcoinArchiveOptions,
) -> Result<GroupOutcome, ProjectionError> {
    let outcome = match result {
        Ok(outcome) => outcome,
        Err(error) => return Ok(funding_failure(error)),
    };
    let settled = match outcome {
        FundingPreparationDisposition::Prepared(value) => Settled::Prepared(value),
        FundingPreparationDisposition::Skipped(skip) => Settled::Skipped(reason(&skip)?),
        FundingPreparationDisposition::NeedsReview(review) => {
            Settled::NeedsReview(reason(&review)?)
        }
        FundingPreparationDisposition::Failed(error) => {
            Settled::Failed(reason(&error.to_string())?)
        }
    };
    let rules = || {
        super::super::prepare::prepare_funding_rules(group, scope, options).map_err(
            ProjectionError::invalid_because("Bitcoin funding account rules are invalid"),
        )
    };
    settle(
        "funding",
        settled,
        |prepared| Ok(prepared.journalize(&rules()?)),
        |_| Ok(()),
    )
}

fn funding_failure(error: String) -> GroupOutcome {
    lifecycle::outcome("funding", "failed", serde_json::Value::String(error), true)
}

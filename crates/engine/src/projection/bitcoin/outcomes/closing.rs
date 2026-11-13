#![doc = r" Durable materialization of retained cooperative closing applications."]

use super::super::{BitcoinArchiveOptions, ProjectionError};
use super::lifecycle::{Settled, begin, settle};
use super::materialize::GroupOutcome;
use super::reason::reason;
use crate::projection::process_bitcoin::EvidenceGroup;
use clams_core::closing::ClosingPreparationDisposition;

pub(super) fn closing_outcome(
    group: &EvidenceGroup,
    txid: &str,
    options: &BitcoinArchiveOptions,
    scope: &clams_bitcoin::archive::BitcoinArchiveScope,
) -> Result<GroupOutcome, ProjectionError> {
    let result = super::super::prepare::closing::prepare_with_application(group, txid, options);
    let prepared = match begin("closing", result) {
        Ok(prepared) => prepared,
        Err(stopped) => return Ok(stopped),
    };
    let rules = super::super::prepare::prepare_closing_rules(group, scope, options).map_err(
        ProjectionError::invalid_because("Bitcoin closing account rules are invalid"),
    )?;
    let settled = match prepared.closing.disposition {
        ClosingPreparationDisposition::Prepared(value) => Settled::Prepared(value),
        ClosingPreparationDisposition::Skipped(skip) => Settled::Skipped(reason(&skip)?),
        ClosingPreparationDisposition::NeedsReview(review) => {
            Settled::NeedsReview(reason(&review)?)
        }
        ClosingPreparationDisposition::Failed(error) => {
            Settled::Failed(reason(&error.to_string())?)
        }
    };
    settle(
        "closing",
        settled,
        |value| Ok(value.journalize(&rules)),
        |_| Ok(()),
    )
}

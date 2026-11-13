#![doc = r" Pure cooperative-close composition with owned historical transaction evidence."]
mod bindings;
mod bounds;
mod prepared;
mod source;
mod transaction;
mod types;
pub use prepared::*;
pub use types::*;

use crate::channel_close::prepare_close;
use clams_journal::rules::AccountRules;
use clams_ledger::AssetId;

#[doc = r" Validates and atomically plans one cooperative channel close."]
#[doc = r""]
#[doc = r" Retain the audit and disposition together. The archive must durably resolve"]
#[doc = r" all original source and ownership contents, including rejected oversized"]
#[doc = r" inputs. This function establishes no history coverage, chain authenticity or"]
#[doc = r" peer signature validity. Historical audits must not be replaced by a node's"]
#[doc = r" latest channel summary. Never separately publish ordinary Bitcoin postings"]
#[doc = r" for this same transaction."]
#[must_use]
pub fn process_channel_close(
    request: ClosingRequest<'_>,
    asset: AssetId,
    rules: &AccountRules,
    limits: ClosingProcessingLimits,
) -> ClosingOutcome {
    prepare_channel_close(request, asset, limits).finish(rules)
}

#[doc = r" Validates complete close evidence and plans independently of account rules."]
#[must_use]
pub fn prepare_channel_close(
    request: ClosingRequest<'_>,
    asset: AssetId,
    limits: ClosingProcessingLimits,
) -> ClosingPreparationOutcome {
    prepare_close(request, asset, limits)
}

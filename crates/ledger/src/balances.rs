#![doc = r" Exact balance calculation over validated journals."]
#![doc = r""]
#![doc = r" This module only calculates from caller-supplied facts. It does not decide"]
#![doc = r" whether account identifiers belong to a chart, infer missing history, value"]
#![doc = r" assets, or read journals from storage."]

use chrono::{DateTime, Utc};

use crate::JournalGroup;

#[doc = r" Calculates deterministic exact balances through an inclusive UTC cutoff."]
#[doc = r""]
#[doc = r" Journal identifiers are checked for duplicates across the entire supplied"]
#[doc = r" slice, including groups outside the selected date window. With an opening,"]
#[doc = r" journals at or before its timestamp are excluded and journals through"]
#[doc = r" `as_of` are included. Without an opening, every journal through `as_of` is"]
#[doc = r" included. Relevant postings and opening entries must use one precision per"]
#[doc = r" asset. Unknown account IDs are accepted because chart validation belongs to"]
#[doc = r" the caller."]
#[doc = r""]
#[doc = r" The calculation uses `O(g log g + (p + o + k) log(k + 1))` time and"]
#[doc = r" `O(g + k)` auxiliary memory, where `g` is journal count, `p` is relevant"]
#[doc = r" posting count, `o` is opening-entry count, and `k` is the number of distinct"]
#[doc = r" opening-or-posted concrete keys. Identifier comparison length also affects"]
#[doc = r" comparison cost. This API adds no arbitrary limit to already materialized"]
#[doc = r" input; ingestion code must enforce source-appropriate bounds."]
#[doc = r""]
#[doc = r" An empty complete input is a known zero position; an empty unknown input is not evidence of zero holdings."]
#[doc = r""]
#[doc = r" ```"]
#[doc = r" use clams_ledger::balances::{"]
#[doc = r"     BalanceBasis, BalanceStatus, JournalCoverage, calculate_balances,"]
#[doc = r" };"]
#[doc = r""]
#[doc = r#" let cutoff = "2026-09-05T09:00:00Z".parse()?;"#]
#[doc = r" let known_zero = calculate_balances("]
#[doc = r"     &[], cutoff, BalanceBasis::Inception, JournalCoverage::Complete,"]
#[doc = r" )?;"]
#[doc = r" assert_eq!(known_zero.status(), BalanceStatus::Complete);"]
#[doc = r" assert_eq!(known_zero.closing_balances(), Some([].as_slice()));"]
#[doc = r""]
#[doc = r" let unknown = calculate_balances("]
#[doc = r"     &[], cutoff, BalanceBasis::Unknown, JournalCoverage::Unknown,"]
#[doc = r" )?;"]
#[doc = r" assert_eq!(unknown.status(), BalanceStatus::Unknown);"]
#[doc = r" assert!(unknown.closing_balances().is_none());"]
#[doc = r" # Ok::<(), Box<dyn std::error::Error>>(())"]
#[doc = r" ```"]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`BalanceError`] for a duplicate journal ID, a cutoff before the"]
#[doc = r" opening, mixed asset precision in relevant inputs, or exact overflow."]
pub fn calculate_balances(
    groups: &[JournalGroup],
    as_of: DateTime<Utc>,
    basis: BalanceBasis<'_>,
    coverage: JournalCoverage,
) -> Result<BalanceProjection, BalanceError> {
    validate_unique_journals(groups)?;

    let mut accumulator = accumulator::Accumulator::new(basis)?;
    accumulator.validate_cutoff(as_of)?;
    for group in groups {
        if group.timestamp() <= as_of {
            accumulator.push(group)?;
        }
    }
    accumulator.project(as_of, coverage)
}

mod keys;
pub use keys::{AccountAssetKey, BalanceKey};
mod net;
pub use net::{MovementTotals, NetBalance};
mod opening;
pub use opening::{
    BalanceBasis, BalanceOrigin, BalanceStatus, JournalCoverage, OpeningBalanceEntry,
    OpeningBalances,
};
mod projection;
pub use projection::{AccountAssetBalance, AssetTrialBalance, BalanceProjection, BalanceRow};
mod errors;
pub use errors::{BalanceArithmetic, BalanceError};
mod accumulation;
use accumulation::{
    RunningTotals, add_amount, movement_totals, require_asset_precision, running_totals,
    validate_unique_journals,
};
mod consolidation;
use consolidation::{build_balance_rows, build_trial_balances, consolidate_account_assets};

mod accumulator;
mod stream;
pub use stream::{BalanceMovement, BalanceStream, BalanceStreamSummary};

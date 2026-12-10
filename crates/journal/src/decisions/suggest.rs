#![doc = "Pure, deterministic transfer pairing suggestions over unmatched counterleg candidates."]

mod buckets;
mod ranking;
mod types;

pub use types::{
    DEFAULT_SUGGEST_LIMIT, DEFAULT_SUGGEST_MAX_FEE_BPS, DEFAULT_SUGGEST_WINDOW_SECONDS,
    MAX_SUGGEST_FEE_BPS, MAX_SUGGEST_LIMIT, MAX_SUGGEST_WINDOW_SECONDS, MIN_SUGGEST_LIMIT,
    MIN_SUGGEST_WINDOW_SECONDS, SuggestionSignal, SuggestionTier, TransferSuggestError,
    TransferSuggestPolicy, TransferSuggestion, TransferSuggestionCandidate,
    TransferSuggestionReport,
};

use clams_ledger::{AccountId, Amount, AssetId, ConnectionId, Timestamp};

use super::{
    MAX_STATEMENT_ONCHAIN_SKEW_SECONDS, TransferLinkStatus, TransferTerms, resolve_transfer_link,
};
use buckets::{Bucket, BucketScope, IndexedCandidate, build_buckets};

#[doc = "Basis-point denominator (100% = 10,000 bps)."]
const BPS_SCALE: i128 = 10_000;

#[doc = "Parts-per-million scale used to rank fee ratios without floating point."]
const PPM_SCALE: i128 = 1_000_000;

#[doc = "Nanoseconds per second for exact sliding-window comparisons."]
const NANOS_PER_SECOND: i128 = 1_000_000_000;

struct WindowBounds {
    max_forward_nanos: i128,
    max_reverse_nanos: i128,
}

#[derive(Clone, Copy, Default)]
struct PairFilter {
    connection: Option<ConnectionId>,
    asset: Option<AssetId>,
    from: Option<Timestamp>,
    to: Option<Timestamp>,
}

impl PairFilter {
    const fn from_policy(policy: &TransferSuggestPolicy) -> Self {
        Self {
            connection: policy.connection_filter,
            asset: policy.asset_filter,
            from: policy.from,
            to: policy.to,
        }
    }
}

pub(super) struct MatchedPair<'a> {
    pub(super) dep_idx: usize,
    pub(super) arr_idx: usize,
    pub(super) dep: &'a TransferSuggestionCandidate,
    pub(super) arr: &'a TransferSuggestionCandidate,
    pub(super) terms: TransferTerms,
    pub(super) time_delta_seconds: i64,
    pub(super) fee_ppm: i128,
}

#[doc = "Finds, validates and deterministically ranks candidate transfer pairs from unmatched endpoints."]
#[doc = "Every returned pair is verified with [`resolve_transfer_link`] against `clearing`."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`TransferSuggestError`] if `policy` bounds are invalid or exact fee arithmetic overflows."]
pub fn suggest_transfers(
    candidates: &[TransferSuggestionCandidate],
    clearing: AccountId,
    policy: &TransferSuggestPolicy,
) -> Result<TransferSuggestionReport, TransferSuggestError> {
    policy.validate()?;
    let bounds = window_bounds(policy.max_window_seconds)?;
    let buckets = build_buckets(candidates, clearing);
    let mut dep_counts = vec![0usize; candidates.len()];
    let mut arr_counts = vec![0usize; candidates.len()];
    let unfiltered = PairFilter::default();
    for bucket in &buckets {
        scan_bucket(bucket, clearing, policy, &unfiltered, &bounds, |pair| {
            if let Some(slot) = dep_counts.get_mut(pair.dep_idx) {
                *slot = slot.saturating_add(1);
            }
            if let Some(slot) = arr_counts.get_mut(pair.arr_idx) {
                *slot = slot.saturating_add(1);
            }
            Ok(())
        })?;
    }
    let output_filter = PairFilter::from_policy(policy);
    let mut top = ranking::TopSuggestions::new(policy.limit);
    for bucket in &buckets {
        scan_bucket(bucket, clearing, policy, &output_filter, &bounds, |pair| {
            top.push(&pair, &dep_counts, &arr_counts)
        })?;
    }
    let (suggestions, truncated) = top.finish();
    Ok(TransferSuggestionReport {
        suggestions,
        truncated,
        candidates_scanned: candidates.len(),
    })
}

fn window_bounds(max_window_seconds: i64) -> Result<WindowBounds, TransferSuggestError> {
    let reverse_seconds = max_window_seconds.min(MAX_STATEMENT_ONCHAIN_SKEW_SECONDS);
    let max_forward_nanos = i128::from(max_window_seconds)
        .checked_mul(NANOS_PER_SECOND)
        .ok_or(TransferSuggestError::ArithmeticOverflow)?;
    let max_reverse_nanos = i128::from(reverse_seconds)
        .checked_mul(NANOS_PER_SECOND)
        .ok_or(TransferSuggestError::ArithmeticOverflow)?;
    Ok(WindowBounds {
        max_forward_nanos,
        max_reverse_nanos,
    })
}

fn scan_bucket<'a, F>(
    bucket: &Bucket<'a>,
    clearing: AccountId,
    policy: &TransferSuggestPolicy,
    filter: &PairFilter,
    bounds: &WindowBounds,
    mut on_match: F,
) -> Result<(), TransferSuggestError>
where
    F: FnMut(MatchedPair<'a>) -> Result<(), TransferSuggestError>,
{
    let mut start = 0usize;
    for dep in &bucket.departures {
        while let Some(arr) = bucket.arrivals.get(start) {
            if is_before_window(
                dep.candidate.facts.at,
                arr.candidate.facts.at,
                bounds.max_reverse_nanos,
            ) {
                start = start.saturating_add(1);
            } else {
                break;
            }
        }
        let Some(slice) = bucket.arrivals.get(start..) else {
            continue;
        };
        for arr in slice {
            if is_after_window(
                dep.candidate.facts.at,
                arr.candidate.facts.at,
                bounds.max_forward_nanos,
            ) {
                break;
            }
            if let Some(pair) = evaluate_pair(
                *dep,
                *arr,
                bucket.scope,
                clearing,
                policy.max_fee_bps,
                filter,
            )? {
                on_match(pair)?;
            }
        }
    }
    Ok(())
}

fn is_before_window(dep_at: Timestamp, arr_at: Timestamp, max_reverse_nanos: i128) -> bool {
    if arr_at >= dep_at {
        return false;
    }
    dep_at
        .signed_nanoseconds_since(arr_at)
        .is_none_or(|nanos| nanos > max_reverse_nanos)
}

fn is_after_window(dep_at: Timestamp, arr_at: Timestamp, max_forward_nanos: i128) -> bool {
    if arr_at <= dep_at {
        return false;
    }
    arr_at
        .signed_nanoseconds_since(dep_at)
        .is_none_or(|nanos| nanos > max_forward_nanos)
}

fn evaluate_pair<'a>(
    dep: IndexedCandidate<'a>,
    arr: IndexedCandidate<'a>,
    scope: BucketScope,
    clearing: AccountId,
    max_fee_bps: u32,
    filter: &PairFilter,
) -> Result<Option<MatchedPair<'a>>, TransferSuggestError> {
    if scope == BucketScope::CrossAssetOrNetwork
        && dep.candidate.facts.asset == arr.candidate.facts.asset
        && dep.candidate.facts.network == arr.candidate.facts.network
    {
        return Ok(None);
    }
    if !matches_pair_filter(dep.candidate, arr.candidate, filter) {
        return Ok(None);
    }
    let TransferLinkStatus::Active(terms) = resolve_transfer_link(
        &dep.candidate.line,
        &arr.candidate.line,
        [Some(&dep.candidate.facts), Some(&arr.candidate.facts)],
        Some(clearing),
    ) else {
        return Ok(None);
    };
    let Some(fee_ppm) = fee_ppm_if_within_bps(dep.candidate.facts.amount, terms.fee, max_fee_bps)?
    else {
        return Ok(None);
    };
    Ok(Some(MatchedPair {
        dep_idx: dep.idx,
        arr_idx: arr.idx,
        dep: dep.candidate,
        arr: arr.candidate,
        terms,
        time_delta_seconds: arr
            .candidate
            .facts
            .at
            .signed_seconds_since(dep.candidate.facts.at),
        fee_ppm,
    }))
}

fn matches_pair_filter(
    dep: &TransferSuggestionCandidate,
    arr: &TransferSuggestionCandidate,
    filter: &PairFilter,
) -> bool {
    if !matches_departure_range(dep.facts.at, filter.from, filter.to) {
        return false;
    }
    if let Some(asset) = filter.asset
        && dep.facts.asset != asset
        && arr.facts.asset != asset
    {
        return false;
    }
    matches_connection_filter(dep, arr, filter.connection)
}

fn matches_departure_range(at: Timestamp, from: Option<Timestamp>, to: Option<Timestamp>) -> bool {
    from.is_none_or(|start| at >= start) && to.is_none_or(|end| at < end)
}

fn matches_connection_filter(
    dep: &TransferSuggestionCandidate,
    arr: &TransferSuggestionCandidate,
    filter: Option<ConnectionId>,
) -> bool {
    let Some(target) = filter else {
        return true;
    };
    let dep_matches = dep
        .facts
        .custodies
        .first()
        .is_some_and(|(c, _)| *c == target);
    let arr_matches = arr
        .facts
        .custodies
        .first()
        .is_some_and(|(c, _)| *c == target);
    dep_matches || arr_matches
}

fn fee_ppm_if_within_bps(
    departure: Amount,
    fee: Amount,
    max_fee_bps: u32,
) -> Result<Option<i128>, TransferSuggestError> {
    let dep_mantissa = departure.value().mantissa();
    let fee_mantissa = fee.value().mantissa();
    if dep_mantissa <= 0 || fee_mantissa < 0 {
        return Ok(None);
    }
    let lhs = fee_mantissa
        .checked_mul(BPS_SCALE)
        .ok_or(TransferSuggestError::ArithmeticOverflow)?;
    let rhs = dep_mantissa
        .checked_mul(i128::from(max_fee_bps))
        .ok_or(TransferSuggestError::ArithmeticOverflow)?;
    if lhs > rhs {
        return Ok(None);
    }
    let fee_ppm = fee_mantissa
        .checked_mul(PPM_SCALE)
        .and_then(|scaled| scaled.checked_div(dep_mantissa))
        .ok_or(TransferSuggestError::ArithmeticOverflow)?;
    Ok(Some(fee_ppm))
}

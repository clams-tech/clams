#![doc = "Deterministic ambiguity counting, tier classification, signal extraction and bounded top-K ranking for transfer suggestions."]

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use clams_ledger::{JournalId, LineId, Timestamp};

use super::{
    MatchedPair, SuggestionSignal, SuggestionTier, TransferSuggestError, TransferSuggestion,
    TransferSuggestionCandidate,
};

#[doc = "Maximum absolute delta in seconds for a unique exact-amount match to earn `SuggestionTier::High`."]
const HIGH_CONFIDENCE_WINDOW_SECONDS: u64 = 3_600;

type SortKey<'a> = (
    SuggestionTier,
    i128,
    u64,
    Timestamp,
    &'a JournalId,
    &'a LineId,
    &'a JournalId,
    &'a LineId,
);

struct RankedSuggestion {
    fee_ppm: i128,
    suggestion: TransferSuggestion,
}

impl Ord for RankedSuggestion {
    fn cmp(&self, other: &Self) -> Ordering {
        sort_key(self.fee_ppm, &self.suggestion).cmp(&sort_key(other.fee_ppm, &other.suggestion))
    }
}

impl PartialOrd for RankedSuggestion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for RankedSuggestion {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for RankedSuggestion {}

pub(super) struct TopSuggestions {
    limit: usize,
    heap: BinaryHeap<RankedSuggestion>,
    truncated: bool,
}

impl TopSuggestions {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            heap: BinaryHeap::with_capacity(limit),
            truncated: false,
        }
    }

    pub(super) fn push(
        &mut self,
        pair: &MatchedPair<'_>,
        dep_counts: &[usize],
        arr_counts: &[usize],
    ) -> Result<(), TransferSuggestError> {
        let from_other = dep_counts
            .get(pair.dep_idx)
            .copied()
            .unwrap_or(1)
            .saturating_sub(1);
        let to_other = arr_counts
            .get(pair.arr_idx)
            .copied()
            .unwrap_or(1)
            .saturating_sub(1);
        let ambiguous_alternatives = from_other
            .checked_add(to_other)
            .ok_or(TransferSuggestError::ArithmeticOverflow)?;
        let shared_key = has_shared_settlement_key(pair.dep, pair.arr);
        let zero_fee = pair.terms.fee.value().is_zero();
        let tier = classify_tier(
            shared_key,
            zero_fee,
            ambiguous_alternatives,
            pair.time_delta_seconds,
        );
        if self.heap.len() >= self.limit {
            self.truncated = true;
            let Some(worst) = self.heap.peek() else {
                return Ok(());
            };
            if pair_sort_key(tier, pair) >= sort_key(worst.fee_ppm, &worst.suggestion) {
                return Ok(());
            }
            self.heap.pop();
        }
        let signals = collect_signals(pair, shared_key, zero_fee);
        self.heap.push(RankedSuggestion {
            fee_ppm: pair.fee_ppm,
            suggestion: TransferSuggestion {
                from: pair.dep.line.clone(),
                to: pair.arr.line.clone(),
                from_at: pair.dep.facts.at,
                to_at: pair.arr.facts.at,
                from_amount: pair.dep.facts.amount,
                to_amount: pair.arr.facts.amount,
                terms: pair.terms,
                time_delta_seconds: pair.time_delta_seconds,
                tier,
                signals,
                ambiguous_alternatives,
            },
        });
        Ok(())
    }

    pub(super) fn finish(self) -> (Vec<TransferSuggestion>, bool) {
        let suggestions = self
            .heap
            .into_sorted_vec()
            .into_iter()
            .map(|ranked| ranked.suggestion)
            .collect();
        (suggestions, self.truncated)
    }
}

fn pair_sort_key<'a>(tier: SuggestionTier, pair: &MatchedPair<'a>) -> SortKey<'a> {
    (
        tier,
        pair.fee_ppm,
        pair.time_delta_seconds.unsigned_abs(),
        pair.dep.facts.at,
        &pair.dep.line.journal_id,
        &pair.dep.line.line_id,
        &pair.arr.line.journal_id,
        &pair.arr.line.line_id,
    )
}

fn sort_key(fee_ppm: i128, item: &TransferSuggestion) -> SortKey<'_> {
    (
        item.tier,
        fee_ppm,
        item.time_delta_seconds.unsigned_abs(),
        item.from_at,
        &item.from.journal_id,
        &item.from.line_id,
        &item.to.journal_id,
        &item.to.line_id,
    )
}

fn has_shared_settlement_key(
    dep: &TransferSuggestionCandidate,
    arr: &TransferSuggestionCandidate,
) -> bool {
    match (dep.settlement_key.as_deref(), arr.settlement_key.as_deref()) {
        (Some(left), Some(right)) => !left.is_empty() && left == right,
        _ => false,
    }
}

const fn classify_tier(
    shared_key: bool,
    zero_fee: bool,
    ambiguous_alternatives: usize,
    time_delta_seconds: i64,
) -> SuggestionTier {
    if shared_key
        || (zero_fee
            && ambiguous_alternatives == 0
            && time_delta_seconds.unsigned_abs() <= HIGH_CONFIDENCE_WINDOW_SECONDS)
    {
        SuggestionTier::High
    } else if zero_fee || ambiguous_alternatives == 0 {
        SuggestionTier::Medium
    } else {
        SuggestionTier::Low
    }
}

fn collect_signals(
    pair: &MatchedPair<'_>,
    shared_key: bool,
    zero_fee: bool,
) -> Vec<SuggestionSignal> {
    let mut signals = Vec::with_capacity(4);
    if zero_fee {
        signals.push(SuggestionSignal::ExactAmount);
    } else {
        signals.push(SuggestionSignal::FeeDeducted);
    }
    if shared_key {
        signals.push(SuggestionSignal::SharedSettlementId);
    }
    if pair.dep.facts.asset != pair.arr.facts.asset {
        signals.push(SuggestionSignal::CrossAssetPeg);
    }
    if pair.arr.facts.at < pair.dep.facts.at {
        signals.push(SuggestionSignal::CrossSourceSkew);
    }
    signals
}

#![doc = "Candidate eligibility filtering, bucketing and deterministic timestamp ordering for transfer suggestions."]

use std::collections::BTreeMap;

use clams_ledger::{AccountId, AssetId, EntrySide, PostingRole};

use super::super::is_bitcoin_peg_code;
use super::TransferSuggestionCandidate;

#[derive(Clone, Copy)]
pub(super) struct IndexedCandidate<'a> {
    pub(super) idx: usize,
    pub(super) candidate: &'a TransferSuggestionCandidate,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum BucketScope {
    SameAssetNetwork,
    CrossAssetOrNetwork,
}

pub(super) struct Bucket<'a> {
    pub(super) departures: Vec<IndexedCandidate<'a>>,
    pub(super) arrivals: Vec<IndexedCandidate<'a>>,
    pub(super) scope: BucketScope,
}

type CandidateSides<'a> = (Vec<IndexedCandidate<'a>>, Vec<IndexedCandidate<'a>>);
type SameBucketMap<'a> = BTreeMap<(AssetId, Option<&'a str>), CandidateSides<'a>>;
type PegBucketMap<'a> = BTreeMap<u8, CandidateSides<'a>>;

pub(super) fn build_buckets(
    candidates: &[TransferSuggestionCandidate],
    clearing: AccountId,
) -> Vec<Bucket<'_>> {
    let (same_buckets, peg_buckets) = partition_candidates(candidates, clearing);
    let mut buckets = Vec::new();
    append_buckets(
        &mut buckets,
        same_buckets.into_values(),
        BucketScope::SameAssetNetwork,
    );
    append_buckets(
        &mut buckets,
        peg_buckets.into_values(),
        BucketScope::CrossAssetOrNetwork,
    );
    buckets
}

fn append_buckets<'a>(
    out: &mut Vec<Bucket<'a>>,
    groups: impl IntoIterator<Item = CandidateSides<'a>>,
    scope: BucketScope,
) {
    for (mut departures, mut arrivals) in groups {
        if departures.is_empty() || arrivals.is_empty() {
            continue;
        }
        sort_bucket(&mut departures);
        sort_bucket(&mut arrivals);
        out.push(Bucket {
            departures,
            arrivals,
            scope,
        });
    }
}

fn partition_candidates(
    candidates: &[TransferSuggestionCandidate],
    clearing: AccountId,
) -> (SameBucketMap<'_>, PegBucketMap<'_>) {
    let mut same: SameBucketMap<'_> = BTreeMap::new();
    let mut peg: PegBucketMap<'_> = BTreeMap::new();
    for (idx, candidate) in candidates.iter().enumerate() {
        if !is_eligible(candidate, clearing) {
            continue;
        }
        let indexed = IndexedCandidate { idx, candidate };
        let same_entry = same
            .entry((candidate.facts.asset, candidate.facts.network.as_deref()))
            .or_default();
        push_by_side(same_entry, indexed);
        if candidate
            .facts
            .asset_code
            .as_deref()
            .is_some_and(is_bitcoin_peg_code)
        {
            let peg_entry = peg.entry(candidate.facts.amount.precision()).or_default();
            push_by_side(peg_entry, indexed);
        }
    }
    (same, peg)
}

fn push_by_side<'a>(bucket: &mut CandidateSides<'a>, indexed: IndexedCandidate<'a>) {
    match indexed.candidate.facts.side {
        EntrySide::Debit => bucket.0.push(indexed),
        EntrySide::Credit => bucket.1.push(indexed),
    }
}

fn is_eligible(candidate: &TransferSuggestionCandidate, clearing: AccountId) -> bool {
    let facts = &candidate.facts;
    !facts.excluded
        && facts.account_override.is_none()
        && facts.ledger_role == PostingRole::General
        && !facts.amount.value().is_zero()
        && !facts.native_relation
        && facts.account_id != clearing
        && facts.counterparty
        && facts.custodies.len() == 1
}

fn sort_bucket(items: &mut [IndexedCandidate<'_>]) {
    items.sort_unstable_by(|left, right| {
        (
            left.candidate.facts.at,
            &left.candidate.line.journal_id,
            &left.candidate.line.line_id,
        )
            .cmp(&(
                right.candidate.facts.at,
                &right.candidate.line.journal_id,
                &right.candidate.line.line_id,
            ))
    });
}

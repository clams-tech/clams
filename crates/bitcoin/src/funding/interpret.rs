#![doc = r" Interpretation of observed channel funding outputs into funding identities."]
use std::collections::{BTreeMap, BTreeSet};

use bitcoin::{Network, OutPoint, Transaction};

use super::types::{
    FundingError, FundingIdentity, FundingInterpretation, FundingLimits, FundingObservation,
    FundingReview, FundingReviewReason, FundingSide, FundingTerms, VerifiedChannelFunding,
};

const MAX_SAT: u64 = 2_100_000_000_000_000;

#[doc = r" Validates supported opening economics against one borrowed transaction."]
#[doc = r""]
#[doc = r" Duplicate assertions are idempotent, and aliases retain their provenance."]
#[doc = r" Partial assertions may supplement one another only when all present facts"]
#[doc = r" agree. Any review must prevent transaction-wide accounting publication."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns an error for resource overflow, invalid transaction binding, keys,"]
#[doc = r" scripts, or monetary arithmetic. Coinbase transactions cannot fund channels."]
pub fn interpret_channel_funding(
    network: Network,
    transaction: &Transaction,
    observations: &[FundingObservation],
    limits: FundingLimits,
) -> Result<FundingInterpretation, FundingError> {
    if observations.len() > limits.max_observations
        || transaction.total_size() > limits.max_transaction_bytes
    {
        return Err(FundingError::LimitExceeded);
    }
    let (groups, reused) = group_observations(transaction, observations)?;
    let mut result = FundingInterpretation {
        channels: Vec::new(),
        reviews: Vec::new(),
    };
    for (outpoint, mut records) in groups {
        records.sort_by(|left, right| {
            canonical(left)
                .cmp(&canonical(right))
                .then_with(|| left.cmp(right))
        });
        records.dedup();
        let identity = FundingIdentity { network, outpoint };
        let keys: BTreeSet<_> = records
            .iter()
            .filter_map(|record| record.funding_keys)
            .map(sorted_keys)
            .collect();
        let terms: BTreeSet<_> = records
            .iter()
            .filter_map(|record| record.terms.clone())
            .map(sorted_terms)
            .collect();
        let reason = if reused.contains(&outpoint) || keys.len() > 1 || terms.len() > 1 {
            Some(FundingReviewReason::ConflictingEvidence)
        } else if keys.is_empty() {
            Some(FundingReviewReason::MissingFundingKeys)
        } else if terms.is_empty() {
            Some(FundingReviewReason::MissingOpeningTerms)
        } else {
            None
        };
        if let Some(reason) = reason {
            result.reviews.push(FundingReview {
                identity,
                reason,
                observations: records.into_iter().cloned().collect(),
            });
        } else if let (Some(keys), Some(terms)) =
            (keys.into_iter().next(), terms.into_iter().next())
        {
            let output_index = usize::try_from(outpoint.vout)
                .map_err(|source| FundingError::OutpointIndex { outpoint, source })?;
            let output = transaction
                .output
                .get(output_index)
                .ok_or(FundingError::OutpointMismatch(outpoint))?;
            let sides = validate_sides(keys, &terms, output.value.to_sat(), outpoint)?;
            let evidence = records
                .iter()
                .map(|record| record.evidence.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            result.channels.push(VerifiedChannelFunding {
                identity,
                sides,
                terms,
                evidence,
            });
        }
    }
    Ok(result)
}

type ObservationGroups<'a> = BTreeMap<OutPoint, Vec<&'a FundingObservation>>;

fn group_observations<'a>(
    transaction: &Transaction,
    observations: &'a [FundingObservation],
) -> Result<(ObservationGroups<'a>, BTreeSet<OutPoint>), FundingError> {
    let mut groups = BTreeMap::new();
    let mut records = BTreeMap::new();
    let mut reused = BTreeSet::new();
    for observation in observations {
        let output_index = usize::try_from(observation.outpoint.vout).map_err(|source| {
            FundingError::OutpointIndex {
                outpoint: observation.outpoint,
                source,
            }
        })?;
        if transaction.output.get(output_index).is_none() {
            return Err(FundingError::OutpointMismatch(observation.outpoint));
        }
        if let Some(previous) = records.insert(&observation.evidence, observation)
            && canonical(previous) != canonical(observation)
        {
            reused.insert(previous.outpoint);
            reused.insert(observation.outpoint);
        }
        groups
            .entry(observation.outpoint)
            .or_insert_with(Vec::new)
            .push(observation);
    }
    Ok((groups, reused))
}

fn sorted_keys(mut keys: [bitcoin::secp256k1::PublicKey; 2]) -> [bitcoin::secp256k1::PublicKey; 2] {
    keys.sort_by_key(bitcoin::secp256k1::PublicKey::serialize);
    keys
}
fn sorted_terms(mut terms: FundingTerms) -> FundingTerms {
    if let FundingTerms::V2 { contributions } = &mut terms {
        contributions.sort_by_key(|side| side.funding_key.serialize());
    }
    terms
}
fn canonical(
    record: &FundingObservation,
) -> (
    bitcoin::OutPoint,
    Option<[bitcoin::secp256k1::PublicKey; 2]>,
    Option<FundingTerms>,
    &crate::EvidenceRef,
) {
    (
        record.outpoint,
        record.funding_keys.map(sorted_keys),
        record.terms.clone().map(sorted_terms),
        &record.evidence,
    )
}

fn validate_sides(
    keys: [bitcoin::secp256k1::PublicKey; 2],
    terms: &FundingTerms,
    capacity: u64,
    outpoint: bitcoin::OutPoint,
) -> Result<[FundingSide; 2], FundingError> {
    let [first_key, second_key] = keys;
    if first_key == second_key {
        return Err(FundingError::InvalidKeys(outpoint));
    }
    if capacity == 0 || capacity > MAX_SAT {
        return Err(FundingError::InvalidAmount(outpoint));
    }
    let mut sides = keys.map(|funding_key| FundingSide {
        funding_key,
        contribution_sat: 0,
        opening_balance_msat: 0,
    });
    match terms {
        FundingTerms::V1 {
            funder, push_msat, ..
        } => {
            let capacity_msat = capacity
                .checked_mul(1000)
                .ok_or(FundingError::InvalidAmount(outpoint))?;
            if outpoint.vout > u32::from(u16::MAX) || *push_msat > capacity_msat {
                return Err(FundingError::InvalidAmount(outpoint));
            }
            let index = keys
                .iter()
                .position(|key| key == funder)
                .ok_or(FundingError::InvalidKeys(outpoint))?;
            let [first, second] = &mut sides;
            let (funder_side, other_side) = match index {
                0 => (first, second),
                1 => (second, first),
                _ => return Err(FundingError::InvalidKeys(outpoint)),
            };
            funder_side.contribution_sat = capacity;
            funder_side.opening_balance_msat = capacity_msat
                .checked_sub(*push_msat)
                .ok_or(FundingError::InvalidAmount(outpoint))?;
            other_side.opening_balance_msat = *push_msat;
        }
        FundingTerms::V2 { contributions } => {
            let [first_contribution, second_contribution] = contributions;
            if first_contribution.funding_key != first_key
                || second_contribution.funding_key != second_key
            {
                return Err(FundingError::InvalidKeys(outpoint));
            }
            let sum = first_contribution
                .amount_sat
                .checked_add(second_contribution.amount_sat)
                .ok_or(FundingError::InvalidAmount(outpoint))?;
            if sum != capacity {
                return Err(FundingError::InvalidAmount(outpoint));
            }
            for (side, contribution) in sides.iter_mut().zip(contributions) {
                side.contribution_sat = contribution.amount_sat;
                side.opening_balance_msat = contribution
                    .amount_sat
                    .checked_mul(1000)
                    .ok_or(FundingError::InvalidAmount(outpoint))?;
            }
        }
    }
    Ok(sides)
}

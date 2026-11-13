#![doc = "Reconciliation of expected channel movements against supporting evidence."]
use std::collections::{BTreeMap, BTreeSet};

use super::{MAX_GROUP_RECORDS, Movement, MovementKey, MovementReview, validate_id};

#[doc = r" An explicit binding to an already constructed accounting leg."]
#[doc = r" Caller evidence, not amount/time similarity, must establish this binding."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedMovement {
    #[doc = r" Exact native amounts expected for this leg, including fee evidence."]
    pub movement: Movement,
    #[doc = r" Existing economic source identity; reconciliation never creates it."]
    pub economic_source_id: String,
    #[doc = r" Existing principal/fee leg identity within that source."]
    pub leg_id: String,
}

#[doc = r" Retain this support alongside the existing source; do not post it again."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovementSupport {
    #[doc = r" Native supporting record identity."]
    pub key: MovementKey,
    #[doc = r" Existing economic source identity."]
    pub economic_source_id: String,
    #[doc = r" Existing accounting leg identity."]
    pub leg_id: String,
}

#[doc = r" Reconciles a complete, bounded group using explicit exact identity bindings."]
#[doc = r" Identical duplicates are idempotent and permutation does not change output."]
#[doc = r" Unknown fee (`None`) on either side cannot support an exact fee assertion."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns typed review for resource, identity, missing, or amount/fee conflicts."]
pub fn reconcile_group(
    expected: &[ExpectedMovement],
    observed: &[Movement],
) -> Result<Vec<MovementSupport>, MovementReview> {
    if expected.len() > MAX_GROUP_RECORDS || observed.len() > MAX_GROUP_RECORDS {
        return Err(MovementReview::ResourceLimit);
    }
    let mut expectations = BTreeMap::new();
    let mut legs = BTreeSet::new();
    for item in expected {
        item.movement.validate()?;
        validate_id(&item.economic_source_id)?;
        validate_id(&item.leg_id)?;
        if let Some(previous) = expectations.insert(&item.movement.key, item) {
            if previous != item {
                return Err(MovementReview::ConflictingIdentity);
            }
        } else if !legs.insert((&item.economic_source_id, &item.leg_id)) {
            return Err(MovementReview::DuplicateLeg);
        }
    }
    let mut observations = BTreeMap::new();
    for item in observed {
        item.validate()?;
        if observations
            .insert(&item.key, item)
            .is_some_and(|previous| previous != item)
        {
            return Err(MovementReview::ConflictingIdentity);
        }
    }
    if observations
        .keys()
        .any(|key| !expectations.contains_key(key))
    {
        return Err(MovementReview::UnexpectedMovement);
    }
    expectations
        .into_iter()
        .map(|(key, expected)| {
            let actual = observations
                .get(key)
                .ok_or(MovementReview::MissingMovement)?;
            let wanted = &expected.movement;
            if actual.account != wanted.account {
                return Err(MovementReview::Account);
            }
            if actual.credit_msat != wanted.credit_msat || actual.debit_msat != wanted.debit_msat {
                return Err(MovementReview::Amount);
            }
            if actual.fee_msat.is_none() || actual.fee_msat != wanted.fee_msat {
                return Err(MovementReview::Fee);
            }
            Ok(MovementSupport {
                key: key.clone(),
                economic_source_id: expected.economic_source_id.clone(),
                leg_id: expected.leg_id.clone(),
            })
        })
        .collect()
}

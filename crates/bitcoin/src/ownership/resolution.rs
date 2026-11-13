#![doc = r" Resolution."]

use std::collections::BTreeMap;

use super::index::IndexedClaim;
use super::{OwnershipAssertion, OwnershipResolution, ResolvedOwnership, WalletSources};
use clams_ledger::ConnectionId;

pub(super) fn resolve_claims(
    sources: &WalletSources,
    claims: Vec<&IndexedClaim>,
) -> OwnershipResolution {
    let mut assertions = BTreeMap::<ConnectionId, WalletAssertions>::new();
    for claim in &claims {
        let state = assertions.entry(claim.wallet).or_default();
        match claim.claim.assertion {
            OwnershipAssertion::Owned => state.owned = true,
            OwnershipAssertion::NotOwned => state.not_owned = true,
        }
    }

    let owned_wallets: Vec<_> = assertions
        .iter()
        .filter_map(|(wallet, state)| state.owned.then_some(*wallet))
        .collect();
    let contradictory = assertions
        .values()
        .any(|state| state.owned && state.not_owned);
    if contradictory || owned_wallets.len() > 1 {
        return OwnershipResolution::Conflict {
            claims: claims
                .into_iter()
                .map(|indexed| indexed.claim.clone())
                .collect(),
        };
    }

    let ownership = if let Some(wallet) = owned_wallets.first() {
        ResolvedOwnership::Owned(*wallet)
    } else if sources
        .wallets
        .iter()
        .all(|wallet| assertions.get(wallet).is_some_and(|state| state.not_owned))
    {
        ResolvedOwnership::OutsideScope
    } else {
        ResolvedOwnership::Unknown
    };
    let mut evidence: Vec<_> = claims
        .into_iter()
        .map(|indexed| indexed.claim.evidence.clone())
        .collect();
    evidence.sort_unstable();
    evidence.dedup();
    OwnershipResolution::Resolved {
        ownership,
        evidence,
    }
}

#[derive(Debug, Default)]
pub(super) struct WalletAssertions {
    pub(super) owned: bool,
    pub(super) not_owned: bool,
}

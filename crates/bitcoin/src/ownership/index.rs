#![doc = r" Index."]

use std::borrow::Cow;
use std::collections::BTreeMap;

use super::{
    OwnershipClaim, OwnershipError, OwnershipLimits, OwnershipResolution, OwnershipTarget,
    ResolvedOwnership, WalletSources, resolve_claims,
};
use bitcoin::{Network, OutPoint, Script, ScriptBuf};
use clams_ledger::ConnectionId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IndexedClaim {
    pub(super) claim: OwnershipClaim,
    pub(super) wallet: ConnectionId,
}

#[doc = r" An immutable index of bounded, validated ownership evidence."]
#[doc = r""]
#[doc = r" Every claim must match the explicit network of this ownership scope."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnershipIndex {
    pub(super) network: Network,
    pub(super) sources: WalletSources,
    pub(super) outpoints: BTreeMap<OutPoint, Vec<IndexedClaim>>,
    pub(super) scripts: BTreeMap<ScriptBuf, Vec<IndexedClaim>>,
    pub(super) outpoint_summaries: BTreeMap<OutPoint, OwnershipResolution>,
    pub(super) script_summaries: BTreeMap<ScriptBuf, OwnershipResolution>,
    pub(super) missing: ResolvedOwnership,
}

impl OwnershipIndex {
    #[doc = r" Validates and indexes ownership claims."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`OwnershipError`] when claim or script bounds are exceeded,"]
    #[doc = r" evidence names a source outside the supplied mappings, or a claim's"]
    #[doc = r" network differs from the requested index network."]
    pub fn try_new(
        network: Network,
        sources: WalletSources,
        claims: Vec<OwnershipClaim>,
        limits: OwnershipLimits,
    ) -> Result<Self, OwnershipError> {
        if sources.sources.len() > limits.sources {
            return Err(OwnershipError::TooManySources {
                actual: sources.sources.len(),
                maximum: limits.sources,
            });
        }
        if claims.len() > limits.claims {
            return Err(OwnershipError::TooManyClaims {
                actual: claims.len(),
                maximum: limits.claims,
            });
        }
        let mut indexed_claims = Vec::with_capacity(claims.len());
        for claim in claims {
            if claim.network != network {
                return Err(OwnershipError::WrongNetwork {
                    expected: network,
                    actual: claim.network,
                });
            }
            let wallet = sources.wallet_for(claim.evidence.source()).ok_or_else(|| {
                OwnershipError::UnknownSource {
                    source_id: claim.evidence.source().clone(),
                }
            })?;
            if let OwnershipTarget::Script(script) = &claim.target
                && script.len() > limits.script_bytes
            {
                return Err(OwnershipError::ScriptTooLarge {
                    actual: script.len(),
                    maximum: limits.script_bytes,
                });
            }
            indexed_claims.push(IndexedClaim { claim, wallet });
        }

        indexed_claims.sort_unstable_by(|first, second| first.claim.cmp(&second.claim));
        indexed_claims.dedup_by(|first, second| first.claim == second.claim);
        let mut outpoints = BTreeMap::<_, Vec<_>>::new();
        let mut scripts = BTreeMap::<_, Vec<_>>::new();
        for indexed_claim in indexed_claims {
            match &indexed_claim.claim.target {
                OwnershipTarget::OutPoint(outpoint) => {
                    outpoints.entry(*outpoint).or_default().push(indexed_claim);
                }
                OwnershipTarget::Script(script) => {
                    scripts
                        .entry(script.clone())
                        .or_default()
                        .push(indexed_claim);
                }
            }
        }

        let outpoint_summaries = outpoints
            .iter()
            .map(|(key, claims)| (*key, resolve_claims(&sources, claims.iter().collect())))
            .collect();
        let script_summaries = scripts
            .iter()
            .map(|(key, claims)| {
                (
                    key.clone(),
                    resolve_claims(&sources, claims.iter().collect()),
                )
            })
            .collect();
        Ok(Self {
            network,
            sources,
            outpoints,
            scripts,
            outpoint_summaries,
            script_summaries,
            missing: ResolvedOwnership::Unknown,
        })
    }

    #[doc = r" Treats unmatched outpoints and scripts as outside the ownership scope."]
    #[must_use]
    pub const fn treat_missing_as_unowned(mut self) -> Self {
        self.missing = ResolvedOwnership::OutsideScope;
        self
    }

    #[doc = r" Returns the network required by every retained claim."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the source-to-wallet mappings used by this index."]
    #[must_use]
    pub const fn sources(&self) -> &WalletSources {
        &self.sources
    }

    #[doc = r" Resolves all claims matching either the outpoint or the script."]
    #[doc = r""]
    #[doc = r" The script lookup borrows the caller's script and does not allocate a"]
    #[doc = r" lookup key."]
    #[must_use]
    pub fn resolve(&self, outpoint: OutPoint, script: &Script) -> OwnershipResolution {
        self.resolve_shared(outpoint, script).into_owned()
    }

    #[doc = r" Borrows a precomputed answer when only one target matches."]
    #[doc = r""]
    #[doc = r" Matching both targets combines their assertions because each can conflict"]
    #[doc = r" with the other. Repeated scripts with no outpoint claim reuse one summary."]
    #[must_use]
    pub fn resolve_shared(
        &self,
        outpoint: OutPoint,
        script: &Script,
    ) -> Cow<'_, OwnershipResolution> {
        match (
            self.outpoint_summaries.get(&outpoint),
            self.script_summaries.get(script),
        ) {
            (Some(summary), None) | (None, Some(summary)) => return Cow::Borrowed(summary),
            (None, None) => {
                return Cow::Owned(OwnershipResolution::Resolved {
                    ownership: self.missing,
                    evidence: Vec::new(),
                });
            }
            (Some(_), Some(_)) => {}
        }
        let outpoint_claims = self.outpoints.get(&outpoint).into_iter().flatten();
        let script_claims = self.scripts.get(script).into_iter().flatten();
        let mut claims: Vec<_> = outpoint_claims.chain(script_claims).collect();
        claims.sort_unstable_by(|first, second| first.claim.cmp(&second.claim));
        claims.dedup_by(|first, second| first.claim == second.claim);
        Cow::Owned(resolve_claims(&self.sources, claims))
    }
}

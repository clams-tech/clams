#![doc = "One derived script of a scan window as supplied by the plan."]

use bitcoin::Network;
use clams_bitcoin_wallet::definition::{DefinitionLimits, DerivationRange, WalletMember};

use super::plan::MemberSpec;
use crate::connections::onchain_source::ResolvedOnchainSource;

#[doc = "One derived script of a window, as supplied by the plan's derivation."]
#[non_exhaustive]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptEntry {
    #[doc = "Derivation index inside the member."]
    pub index: u32,
    #[doc = "Raw scriptPubKey bytes."]
    pub script: Vec<u8>,
}

impl ScriptEntry {
    #[doc = "Builds a derived script entry from its index and scriptPubKey bytes."]
    #[must_use]
    pub const fn new(index: u32, script: Vec<u8>) -> Self {
        Self { index, script }
    }
}

#[doc = "Why a plan could not derive the scripts a sync asked for."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum DeriveError {
    #[doc = "The wallet definition rejected a derivation request."]
    #[error("wallet derivation was rejected: {0}")]
    Definition(#[from] clams_bitcoin_wallet::definition::DefinitionError),
    #[doc = "An index was outside the range the plan can represent."]
    #[error("derivation index is out of range: {0}")]
    OutOfRange(#[from] std::num::TryFromIntError),
    #[doc = "The plan has no such member or script range."]
    #[error("script derivation named a member or range the plan does not have")]
    UnknownMember,
}

const MAX_DERIVATION_BATCH: u32 = 256;

#[doc = "Where a connection's scripts come from."]
pub(crate) enum ScriptSource {
    #[doc = "Descriptor or xpub members derived on demand, in member order."]
    Derived(Vec<WalletMember>),
    #[doc = "A fixed script list scanned as a single member."]
    Fixed(Vec<Vec<u8>>),
}

#[doc = "A connection's chain-archive sync: its resolved source and its script plan."]
pub(crate) struct ArchivePlan {
    pub(crate) source: ResolvedOnchainSource,
    pub(crate) plan: ChainPlan,
}

#[doc = "Everything an archive sync needs to know about a connection's scripts."]
pub(crate) struct ChainPlan {
    pub(crate) network: Network,
    pub(crate) members: Vec<MemberSpec>,
    pub(crate) source: ScriptSource,
}

impl ChainPlan {
    #[doc = "Derives the scripts of `member` for indexes `start..end`."]
    pub(crate) fn derive(
        &self,
        member: u32,
        start: u32,
        end: u32,
    ) -> Result<Vec<ScriptEntry>, DeriveError> {
        match &self.source {
            ScriptSource::Derived(members) => {
                let member = members
                    .get(usize::try_from(member)?)
                    .ok_or(DeriveError::UnknownMember)?;
                let limits = DefinitionLimits::try_new(16 * 1024, 1_024, MAX_DERIVATION_BATCH)?;
                let range = DerivationRange::try_new(start, end)?;
                let derived = member.derive(range, limits)?;
                Ok(derived
                    .iter()
                    .map(|script| ScriptEntry {
                        index: script.index(),
                        script: script.script_pubkey().as_bytes().to_vec(),
                    })
                    .collect())
            }
            ScriptSource::Fixed(scripts) => {
                let from = usize::try_from(start)?;
                let to = usize::try_from(end)?;
                let window = scripts.get(from..to).ok_or(DeriveError::UnknownMember)?;
                (start..end)
                    .zip(window)
                    .map(|(index, script)| {
                        Ok(ScriptEntry {
                            index,
                            script: script.clone(),
                        })
                    })
                    .collect()
            }
        }
    }
}

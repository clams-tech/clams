#![doc = "Transfer endpoint sum over managed and Lightning sources."]
use super::{
    LightningTransferEndpoint, ManagedTransferEndpoint, ManagedTransferError, TransferDirection,
};
use crate::JournalPlan;
use clams_ledger::{AssetId, ConnectionId, DateTime, LineId, Utc};
use serde::{Deserialize, Serialize};

#[doc = r" Explicit custody domain of one independently planned transfer endpoint."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum TransferEndpoint {
    #[doc = r" Source-identified managed BTC event with complete explicit fees."]
    Managed(ManagedTransferEndpoint),
    #[doc = r" Complete settled ordinary Lightning payment or invoice."]
    Lightning(Box<LightningTransferEndpoint>),
}
impl From<ManagedTransferEndpoint> for TransferEndpoint {
    fn from(value: ManagedTransferEndpoint) -> Self {
        Self::Managed(value)
    }
}
impl From<LightningTransferEndpoint> for TransferEndpoint {
    fn from(value: LightningTransferEndpoint) -> Self {
        Self::Lightning(Box::new(value))
    }
}
impl TransferEndpoint {
    #[doc = r" Independently generated source journal identity."]
    #[must_use]
    pub fn source_id(&self) -> &str {
        match self {
            Self::Managed(e) => &e.facts().source_id,
            Self::Lightning(e) => e.source_id(),
        }
    }
    #[doc = r" Logical custody wallet identity."]
    #[must_use]
    pub fn wallet_id(&self) -> &str {
        match self {
            Self::Managed(e) => &e.facts().wallet_id,
            Self::Lightning(e) => e.wallet_id(),
        }
    }
    #[doc = r" Explicit BTC asset identity."]
    #[must_use]
    pub fn asset_id(&self) -> &str {
        match self {
            Self::Managed(e) => &e.facts().asset_id,
            Self::Lightning(e) => e.asset_id(),
        }
    }
    #[doc = r" Bitcoin network name."]
    #[must_use]
    pub fn network(&self) -> &str {
        match self {
            Self::Managed(e) => &e.facts().network,
            Self::Lightning(e) => e.network(),
        }
    }
    #[doc = r" Retained endpoint revision."]
    #[must_use]
    pub fn revision(&self) -> u64 {
        match self {
            Self::Managed(e) => e.facts().revision,
            Self::Lightning(e) => e.revision(),
        }
    }
    #[doc = r" Exact principal direction, excluding separate fees."]
    #[must_use]
    pub fn direction(&self) -> TransferDirection {
        match self {
            Self::Managed(e) => e.facts().direction,
            Self::Lightning(e) => e.direction(),
        }
    }
    #[doc = r" Exact linked principal in millisatoshis."]
    #[must_use]
    pub fn principal_msat(&self) -> u64 {
        match self {
            Self::Managed(e) => e.facts().principal_msat,
            Self::Lightning(e) => e.principal_msat(),
        }
    }
    #[doc = r" Typed wallet identity."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid identity error."]
    pub fn wallet(&self) -> Result<ConnectionId, ManagedTransferError> {
        Ok(self.wallet_id().parse()?)
    }
    #[doc = r" Typed asset identity."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid identity error."]
    pub fn asset(&self) -> Result<AssetId, ManagedTransferError> {
        Ok(self.asset_id().parse()?)
    }
    #[doc = r" Independently validates and plans the original event."]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid or incomplete underlying evidence errors."]
    pub fn plan(&self) -> Result<JournalPlan, ManagedTransferError> {
        match self {
            Self::Managed(e) => e.plan(),
            Self::Lightning(e) => e.plan(),
        }
    }
    #[doc = r" Exact principal counterleg selected for matching."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid line identity error."]
    pub fn principal_line_ids(&self) -> Result<Vec<LineId>, ManagedTransferError> {
        match self {
            Self::Lightning(e) => e.principal_line_ids(),
            Self::Managed(_) => Ok(vec![LineId::new("principal:counterparty")?]),
        }
    }
    #[doc = r" Source settlement timestamp."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an invalid endpoint error if retained source facts are invalid."]
    pub fn settled_at(&self) -> Result<DateTime<Utc>, ManagedTransferError> {
        match self {
            Self::Managed(e) => super::endpoint::timestamp(&e.facts().settled_at),
            Self::Lightning(e) => Ok(e.settled_at()),
        }
    }
    #[doc = r" Commits to every retained source fact, including revisions."]
    #[must_use]
    pub fn fingerprint(&self) -> [u8; 32] {
        match self {
            Self::Managed(e) => e.fingerprint(),
            Self::Lightning(e) => e.fingerprint(),
        }
    }
}

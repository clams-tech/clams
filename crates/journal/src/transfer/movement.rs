#![doc = "Single-asset managed movements without transfer matching: statement cash movements and income payouts."]
use clams_ledger::{Amount, AssetId, ConnectionId, JournalId, LineId};
use serde::{Deserialize, Serialize};

use super::ManagedTransferError;
use super::endpoint::{bounded_id, timestamp};
use crate::JournalPlan;
use crate::managed::{ManagedEvent, ManagedKind, plan_managed_event};
use crate::movement::{Charge, ChargeKind, Custody, Holding, Quantity};

#[doc = r" What the statement says happened to the managed balance of one asset."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ManagedMovementKind {
    #[doc = r" Principal enters the managed account from an unknown counterparty."]
    Deposit,
    #[doc = r" Principal leaves the managed account to an unknown counterparty."]
    Withdrawal,
    #[doc = r" A mining reward credited by the custodian."]
    MiningPayout,
    #[doc = r" Interest credited by the custodian."]
    InterestPayout,
}

#[doc = r" Transport facts for one managed movement of one asset and its optional fee."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedMovementInput {
    #[doc = r" Wallet-scoped event identity, including provider stream namespace."]
    pub source_id: String,
    #[doc = r" Logical managed wallet UUID."]
    pub wallet_id: String,
    #[doc = r" Monotonically increasing caller-owned source revision, starting at one."]
    pub revision: u64,
    #[doc = r" Source settlement timestamp in RFC3339 form."]
    pub settled_at: String,
    #[doc = r" What happened to the managed balance."]
    pub kind: ManagedMovementKind,
    #[doc = r" Asset UUID of the moved quantity."]
    pub asset_id: String,
    #[doc = r" Positive plain decimal magnitude in the asset's accounting unit."]
    pub amount: String,
    #[doc = r" Declared decimal precision of the amount."]
    pub precision: u8,
    #[doc = "Positive fee charged from the managed balance in the moved asset at `precision`, beyond a fee-exclusive withdrawal or within a gross deposit."]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fee: Option<String>,
}

#[doc = r" Validated, canonical, serializable source snapshot; deserialization validates it."]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "ManagedMovementInput")]
pub struct ManagedMovement {
    facts: ManagedMovementInput,
}

impl Serialize for ManagedMovement {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.facts.serialize(serializer)
    }
}

impl TryFrom<ManagedMovementInput> for ManagedMovement {
    type Error = ManagedTransferError;

    fn try_from(mut facts: ManagedMovementInput) -> Result<Self, Self::Error> {
        bounded_id(&facts.source_id)?;
        if facts.wallet_id.len() != 36
            || facts.asset_id.len() != 36
            || facts.amount.len() > 64
            || facts.revision == 0
        {
            return Err(ManagedTransferError::InvalidEndpoint);
        }
        facts.wallet_id = facts.wallet_id.parse::<ConnectionId>()?.to_string();
        facts.asset_id = facts.asset_id.parse::<AssetId>()?.to_string();
        facts.amount = Amount::parse(&facts.amount, facts.precision)?.to_string();
        if let Some(fee) = &mut facts.fee {
            *fee = Amount::parse(fee, facts.precision)?.to_string();
        }
        facts.settled_at = timestamp(&facts.settled_at)?.to_rfc3339();
        let value = Self { facts };
        value.event()?;
        Ok(value)
    }
}

impl ManagedMovement {
    #[doc = r" Returns immutable canonical source facts."]
    #[must_use]
    pub const fn facts(&self) -> &ManagedMovementInput {
        &self.facts
    }

    #[doc = r" Returns the validated wallet identity."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an identifier error if stored facts are invalid."]
    pub fn wallet(&self) -> Result<ConnectionId, ManagedTransferError> {
        Ok(self.facts.wallet_id.parse()?)
    }

    #[doc = r" Plans the independent source journal: the principal against the managed rules' counterparty for its kind, plus any fee."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if the managed event cannot be planned."]
    pub fn plan(&self) -> Result<JournalPlan, ManagedTransferError> {
        Ok(plan_managed_event(&self.event()?)?)
    }

    fn event(&self) -> Result<ManagedEvent, ManagedTransferError> {
        let wallet = self.wallet()?;
        let asset = self.facts.asset_id.parse()?;
        let charges = self
            .facts
            .fee
            .as_deref()
            .map(|fee| {
                Ok::<_, ManagedTransferError>(Charge {
                    id: LineId::new("fee")?,
                    holding: Holding {
                        wallet,
                        custody: Custody::Managed,
                        quantity: Quantity {
                            asset,
                            amount: Amount::parse(fee, self.facts.precision)?,
                        },
                    },
                    kind: ChargeKind::Fee,
                })
            })
            .transpose()?;
        Ok(ManagedEvent::try_new(
            JournalId::new(&self.facts.source_id)?,
            wallet,
            timestamp(&self.facts.settled_at)?,
            match self.facts.kind {
                ManagedMovementKind::Deposit => ManagedKind::Deposit,
                ManagedMovementKind::Withdrawal => ManagedKind::Withdrawal,
                ManagedMovementKind::MiningPayout => ManagedKind::MiningPayout,
                ManagedMovementKind::InterestPayout => ManagedKind::InterestPayout,
            },
            Quantity {
                asset,
                amount: Amount::parse(&self.facts.amount, self.facts.precision)?,
            },
            charges.into_iter().collect(),
        )?)
    }
}

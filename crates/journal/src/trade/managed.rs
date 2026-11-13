#![doc = "Managed trade input, quantity and charge types with their validation."]
use clams_ledger::{Amount, ConnectionId, DateTime, IdError, JournalId, LineId, Utc};
use serde::{Deserialize, Serialize};

use super::{TradeError, TradeExecution, plan_execution};
use crate::JournalPlan;
use crate::movement::{Charge, ChargeKind, Custody, Holding, MAX_CHARGES, Quantity};

#[doc = r" Maximum retained identity length in bytes."]
pub const MAX_TRADE_ID_BYTES: usize = 512;
#[doc = r" Source evidence granularity, never inferred from an order identifier."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TradeGranularity {
    #[doc = r" One complete provider fill."]
    IndividualFill,
    #[doc = r" One completed statement transaction, potentially comprising multiple fills."]
    SettledStatementTransaction,
}
#[doc = r" Exact quantity in caller-established asset units."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TradeQuantity {
    #[doc = r" Asset UUID."]
    pub asset_id: String,
    #[doc = r" Plain decimal magnitude in the asset's accounting unit."]
    pub amount: String,
    #[doc = r" Declared decimal precision."]
    pub precision: u8,
}
#[doc = r" Explicit direction of a separately identified charge."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TradeChargeKind {
    #[doc = r" Paid fee."]
    Fee,
    #[doc = r" Explicit fee refund."]
    Rebate,
}
#[doc = r" Separately identified positive charge."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TradeCharge {
    #[doc = r" Stable charge identity."]
    pub id: String,
    #[doc = r" Exact quantity charged."]
    pub quantity: TradeQuantity,
    #[doc = r" Fee or rebate evidence."]
    pub kind: TradeChargeKind,
}
#[doc = r" Transport facts for an explicitly settled managed exchange transaction."]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedTradeInput {
    #[doc = r" Provider-stream scoped transaction identity."]
    pub source_id: String,
    #[doc = r" Owned managed connection UUID."]
    pub wallet_id: String,
    #[doc = r" Positive caller-owned revision."]
    pub revision: u64,
    #[doc = r" Settlement timestamp in RFC3339 form."]
    pub settled_at: String,
    #[doc = r" Evidence granularity of the completed transaction."]
    pub granularity: TradeGranularity,
    #[doc = r" Gross sold quantity, excluding charges."]
    pub sold: TradeQuantity,
    #[doc = r" Gross bought quantity, excluding charges."]
    pub bought: TradeQuantity,
    #[doc = r" Complete separately identified charge collection."]
    pub charges: Vec<TradeCharge>,
}
#[doc = r" Validated canonical managed trade; decoding revalidates every invariant."]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "ManagedTradeInput")]
pub struct ManagedTrade {
    facts: ManagedTradeInput,
}
#[doc = r" Invalid retained trade facts."]
#[derive(Debug, thiserror::Error)]
pub enum ManagedTradeError {
    #[doc = r" Invalid bounds, revision, or timestamp."]
    #[error("invalid managed trade snapshot")]
    InvalidSnapshot,
    #[doc = r" A retained timestamp could not be parsed."]
    #[error("could not parse managed trade timestamp: {reason}")]
    Timestamp {
        #[doc = r" Rendered parser failure."]
        reason: String,
    },
    #[doc = r" Invalid identity."]
    #[error(transparent)]
    Id(#[from] IdError),
    #[doc = r" Invalid exact quantity."]
    #[error(transparent)]
    Amount(#[from] clams_ledger::AmountError),
    #[doc = r" Invalid execution facts or planning failure."]
    #[error(transparent)]
    Trade(#[from] TradeError),
}
impl Serialize for ManagedTrade {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.facts.serialize(serializer)
    }
}
impl TryFrom<ManagedTradeInput> for ManagedTrade {
    type Error = ManagedTradeError;
    fn try_from(mut facts: ManagedTradeInput) -> Result<Self, Self::Error> {
        bounded_id(&facts.source_id)?;
        if facts.wallet_id.len() != 36 || facts.revision == 0 || facts.charges.len() > MAX_CHARGES {
            return Err(ManagedTradeError::InvalidSnapshot);
        }
        facts.wallet_id = facts.wallet_id.parse::<ConnectionId>()?.to_string();
        facts.settled_at = timestamp(&facts.settled_at)?.to_rfc3339();
        canonical_quantity(&mut facts.sold)?;
        canonical_quantity(&mut facts.bought)?;
        for charge in &mut facts.charges {
            bounded_id(&charge.id)?;
            canonical_quantity(&mut charge.quantity)?;
        }
        facts.charges.sort_by(|a, b| a.id.cmp(&b.id));
        let trade = Self { facts };
        trade.execution()?;
        Ok(trade)
    }
}
impl ManagedTrade {
    #[doc = r" Returns canonical immutable facts, including the retained revision."]
    #[must_use]
    pub const fn facts(&self) -> &ManagedTradeInput {
        &self.facts
    }
    #[doc = r" Returns the validated managed connection."]
    #[doc = r" # Errors"]
    #[doc = r" Returns an error if retained identity is invalid."]
    pub fn wallet(&self) -> Result<ConnectionId, ManagedTradeError> {
        Ok(self.facts.wallet_id.parse()?)
    }
    #[doc = r" Plans exact asset counterlegs and separate charges without valuation."]
    #[doc = r" # Errors"]
    #[doc = r" Returns invalid execution or derived identity errors."]
    pub fn plan(&self) -> Result<JournalPlan, ManagedTradeError> {
        Ok(plan_execution(&self.execution()?)?)
    }
    fn execution(&self) -> Result<TradeExecution, ManagedTradeError> {
        let wallet = self.wallet()?;
        let charges = self
            .facts
            .charges
            .iter()
            .map(|charge| {
                Ok(Charge {
                    id: LineId::new(&charge.id)?,
                    holding: holding(&charge.quantity, wallet)?,
                    kind: match charge.kind {
                        TradeChargeKind::Fee => ChargeKind::Fee,
                        TradeChargeKind::Rebate => ChargeKind::Rebate,
                    },
                })
            })
            .collect::<Result<Vec<_>, ManagedTradeError>>()?;
        Ok(TradeExecution::try_new(
            JournalId::new(&self.facts.source_id)?,
            wallet,
            timestamp(&self.facts.settled_at)?,
            holding(&self.facts.sold, wallet)?,
            holding(&self.facts.bought, wallet)?,
            charges,
        )?)
    }
}
fn canonical_quantity(value: &mut TradeQuantity) -> Result<(), ManagedTradeError> {
    if value.asset_id.len() != 36 || value.amount.len() > 64 {
        return Err(ManagedTradeError::InvalidSnapshot);
    }
    value.asset_id = value.asset_id.parse::<clams_ledger::AssetId>()?.to_string();
    value.amount = Amount::parse(&value.amount, value.precision)?.to_string();
    Ok(())
}
fn holding(value: &TradeQuantity, wallet: ConnectionId) -> Result<Holding, ManagedTradeError> {
    Ok(Holding {
        wallet,
        custody: Custody::Managed,
        quantity: Quantity {
            asset: value.asset_id.parse()?,
            amount: Amount::parse(&value.amount, value.precision)?,
        },
    })
}
fn bounded_id(value: &str) -> Result<(), ManagedTradeError> {
    if value.len() > MAX_TRADE_ID_BYTES || value.trim() != value {
        return Err(ManagedTradeError::InvalidSnapshot);
    }
    JournalId::new(value)?;
    Ok(())
}
fn timestamp(value: &str) -> Result<DateTime<Utc>, ManagedTradeError> {
    if value.len() > 64
        || value
            .split_once('.')
            .is_some_and(|(_, suffix)| suffix.bytes().take_while(u8::is_ascii_digit).count() > 9)
    {
        return Err(ManagedTradeError::InvalidSnapshot);
    }
    let time =
        DateTime::parse_from_rfc3339(value).map_err(|error| ManagedTradeError::Timestamp {
            reason: error.to_string(),
        })?;
    if time.timestamp_subsec_nanos() >= 1_000_000_000 {
        return Err(ManagedTradeError::InvalidSnapshot);
    }
    Ok(time.with_timezone(&Utc))
}

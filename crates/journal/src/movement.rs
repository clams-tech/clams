#![doc = r" Exact asset quantities, custody locations, and separately identified charges."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{
    Amount, AmountError, AssetId, ConnectionId, EntrySide, IdError, JournalId, LineId,
};
use thiserror::Error;

use crate::{AccountRole, ActivityKind, PostingIntent};

#[doc = r" An exact amount of one caller-identified asset and unit."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity {
    #[doc = r" Asset identity, including network where economically distinct."]
    pub asset: AssetId,
    #[doc = r" Exact quantity in the asset's consistent accounting unit."]
    pub amount: Amount,
}

#[doc = r" The location of an owned asset balance."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Custody {
    #[doc = r" Ordinary Bitcoin wallet UTXOs."]
    Onchain,
    #[doc = r" Lightning channel value."]
    Lightning,
    #[doc = r" A custodian's account balance."]
    Managed,
    #[doc = r" Liquid wallet outputs."]
    Liquid,
    #[doc = r" A Lightning close or HTLC claim awaiting resolution."]
    ChannelClaim,
}

impl Custody {
    #[doc = r" Returns the account role for this asset location."]
    #[must_use]
    pub const fn account_role(self) -> AccountRole {
        match self {
            Self::Onchain => AccountRole::WalletAsset,
            Self::Lightning => AccountRole::LightningAsset,
            Self::Managed => AccountRole::Managed(crate::ManagedHolding::Custody),
            Self::Liquid => AccountRole::LiquidAsset,
            Self::ChannelClaim => AccountRole::ChannelClaim,
        }
    }
}

#[doc = r" A quantity attributed to an owned wallet and custody location."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Holding {
    #[doc = r" Wallet or account connection owning the value."]
    pub wallet: ConnectionId,
    #[doc = r" Custody location of the value."]
    pub custody: Custody,
    #[doc = r" Exact asset quantity."]
    pub quantity: Quantity,
}

#[doc = r" Whether an explicit charge pays a fee or refunds a previously charged fee."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeKind {
    #[doc = r" Value paid from the stated holding."]
    Fee,
    #[doc = r" An explicitly evidenced fee rebate credited to the holding."]
    Rebate,
}

#[doc = r" One source-identified fee or fee rebate, possibly in a third asset."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Charge {
    #[doc = r" Stable source charge identity, independent of input order."]
    pub id: LineId,
    #[doc = r" Wallet, asset, and quantity charged or rebated."]
    pub holding: Holding,
    #[doc = r" Explicit fee direction; negative monetary magnitudes are never used."]
    pub kind: ChargeKind,
}

#[doc = r" Maximum separately identified charges on one normalized source event."]
pub const MAX_CHARGES: usize = 256;

#[doc = r" Invalid normalized movement evidence."]
#[non_exhaustive]
#[derive(Debug, Error)]
pub enum MovementError {
    #[doc = r" A movement must carry positive value."]
    #[error("{field} must be positive")]
    Zero {
        #[doc = r" Name of the invalid monetary field."]
        field: &'static str,
    },
    #[doc = r" Charge collections are bounded before planning."]
    #[error("too many charges: {actual}, maximum {MAX_CHARGES}")]
    TooManyCharges {
        #[doc = r" Supplied number of charges."]
        actual: usize,
    },
    #[doc = r" Source charge identifiers must be unique."]
    #[error("duplicate charge {0}")]
    DuplicateCharge(LineId),
    #[doc = r" One asset was supplied with inconsistent units."]
    #[error("inconsistent precision for asset {asset}")]
    Precision {
        #[doc = r" Asset whose declared precision conflicts."]
        asset: AssetId,
    },
    #[doc = r" Exact arithmetic failed."]
    #[error(transparent)]
    Amount(#[from] AmountError),
    #[doc = r" A derived identifier was invalid."]
    #[error(transparent)]
    Id(#[from] IdError),
}

pub(crate) const fn positive(quantity: Quantity, field: &'static str) -> Result<(), MovementError> {
    if quantity.amount.value().is_zero() {
        return Err(MovementError::Zero { field });
    }
    Ok(())
}

pub(crate) fn validate_quantities(
    quantities: impl IntoIterator<Item = Quantity>,
) -> Result<(), MovementError> {
    let mut precisions = BTreeMap::new();
    for quantity in quantities {
        if let Some(previous) = precisions.insert(quantity.asset, quantity.amount.precision())
            && previous != quantity.amount.precision()
        {
            return Err(MovementError::Precision {
                asset: quantity.asset,
            });
        }
    }
    Ok(())
}

pub(crate) fn validate_charges(charges: &[Charge]) -> Result<(), MovementError> {
    if charges.len() > MAX_CHARGES {
        return Err(MovementError::TooManyCharges {
            actual: charges.len(),
        });
    }
    let mut seen = BTreeSet::new();
    for charge in charges {
        positive(charge.holding.quantity, "charge")?;
        if !seen.insert(&charge.id) {
            return Err(MovementError::DuplicateCharge(charge.id.clone()));
        }
    }
    Ok(())
}

pub(crate) fn canonicalize_charges(charges: &mut [Charge]) {
    charges.sort_by(|left, right| left.id.cmp(&right.id));
}

pub(crate) fn source_journal_id(
    domain: &str,
    wallet: ConnectionId,
    source: &JournalId,
) -> Result<JournalId, MovementError> {
    Ok(JournalId::new(&format!(
        "{domain}:{wallet}:{}:{source}",
        source.as_str().len()
    ))?)
}

pub(crate) fn intent(
    line: &str,
    holding: Holding,
    side: EntrySide,
    role: AccountRole,
    activity: ActivityKind,
) -> Result<PostingIntent, MovementError> {
    Ok(PostingIntent::new(
        LineId::new(line)?,
        clams_ledger::Instrument::wallet(holding.wallet),
        holding.quantity.asset,
        side,
        holding.quantity.amount,
        role,
        activity,
    ))
}

pub(crate) fn append_charges(
    postings: &mut Vec<PostingIntent>,
    charges: &[Charge],
    activity: ActivityKind,
) -> Result<(), MovementError> {
    for charge in charges {
        let (asset_side, fee_side) = match charge.kind {
            ChargeKind::Fee => (EntrySide::Credit, EntrySide::Debit),
            ChargeKind::Rebate => (EntrySide::Debit, EntrySide::Credit),
        };
        postings.push(intent(
            &format!("charge:{}:asset", charge.id),
            charge.holding,
            asset_side,
            charge.holding.custody.account_role(),
            activity,
        )?);
        postings.push(intent(
            &format!("charge:{}:fee", charge.id),
            charge.holding,
            fee_side,
            AccountRole::Fee,
            activity,
        )?);
    }
    Ok(())
}

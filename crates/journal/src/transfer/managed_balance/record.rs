#![doc = "The managed-balance activity record: one balanced, single-asset provider event and its validation."]

use clams_ledger::{
    Amount, AssetId, ConnectionId, DateTime, EntrySide, MAX_INSTRUMENT_KEY_BYTES, Utc,
};

use super::ManagedBalanceError;

#[doc = r" Maximum bytes of a source event identifier."]
pub const MAX_SOURCE_ID_BYTES: usize = 256;
#[doc = r" Maximum bytes of a leg identifier."]
pub const MAX_LEG_ID_BYTES: usize = 128;
#[doc = r" Maximum bytes of an accounting category."]
pub const MAX_CATEGORY_BYTES: usize = 64;
#[doc = r" Maximum bytes of a transfer link key, the bound of a stored movement link key."]
pub const MAX_LINK_KEY_BYTES: usize = 128;
#[doc = r" Maximum bytes of a description."]
pub const MAX_DESCRIPTION_BYTES: usize = 4_096;
#[doc = r" Maximum legs of one activity."]
pub const MAX_LEGS: usize = 256;
const MAX_SOURCE_TEXT_BYTES: usize = 256;

#[doc = r" Whether a leg increases or decreases the balance of its target."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BalanceEffect {
    #[doc = r" The target's balance grows."]
    Increase,
    #[doc = r" The target's balance shrinks."]
    Decrease,
}

#[doc = r" Whether a provider account holds the owner's money or money the owner owes."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ManagedAccountKind {
    #[doc = r" An asset account, such as a checking or savings account."]
    Deposit,
    #[doc = r" A liability account, such as a credit card."]
    Credit,
}

#[doc = r" What one leg of an activity moves."]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ManagedLegTarget {
    #[doc = r" A provider account of the connection, keyed by the provider's account identifier."]
    ManagedAccount {
        #[doc = r" The provider's account identifier, at most 48 bytes."]
        provider_key: String,
        #[doc = r" Whether the account is a deposit or a credit account."]
        kind: ManagedAccountKind,
    },
    #[doc = r" Income, with the source's category when it has one."]
    Income {
        #[doc = r" Lowercase category, such as `interest`."]
        category: Option<String>,
    },
    #[doc = r" An expense, with the source's category when it has one."]
    Expense {
        #[doc = r" Lowercase category."]
        category: Option<String>,
    },
    #[doc = r" A fee the provider charged, or its rebate."]
    Fee {
        #[doc = r" Lowercase category."]
        category: Option<String>,
    },
    #[doc = r" One side of a transfer whose other side is another activity with the same link key."]
    TransferClearing {
        #[doc = r" The key both sides carry, such as the provider's request identifier."]
        link_key: String,
    },
    #[doc = r" A leg the connector could not classify; it posts as an unknown counterparty."]
    Unclassified {
        #[doc = r" The source's own kind for the leg, when it reports one."]
        source_kind: Option<String>,
        #[doc = r" The side on which the leg increases, so the activity can balance."]
        increases_on: EntrySide,
    },
}

impl ManagedLegTarget {
    #[doc = r" The side on which this target's balance increases."]
    #[must_use]
    pub const fn increases_on(&self) -> EntrySide {
        match self {
            Self::ManagedAccount {
                kind: ManagedAccountKind::Credit,
                ..
            }
            | Self::Income { .. } => EntrySide::Credit,
            Self::ManagedAccount {
                kind: ManagedAccountKind::Deposit,
                ..
            }
            | Self::Expense { .. }
            | Self::Fee { .. }
            | Self::TransferClearing { .. } => EntrySide::Debit,
            Self::Unclassified { increases_on, .. } => *increases_on,
        }
    }

    #[doc = r" The source category of an income, expense or fee leg."]
    #[must_use]
    pub fn category(&self) -> Option<&str> {
        match self {
            Self::Income { category } | Self::Expense { category } | Self::Fee { category } => {
                category.as_deref()
            }
            Self::ManagedAccount { .. }
            | Self::TransferClearing { .. }
            | Self::Unclassified { .. } => None,
        }
    }
}

#[doc = r" One component of an activity: what it moves, in which direction, and how much."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedBalanceLeg {
    #[doc = r" Stable source identity of the leg, unique in its activity; printable ASCII."]
    pub id: String,
    #[doc = r" What the leg moves."]
    pub target: ManagedLegTarget,
    #[doc = r" Whether the target's balance increases or decreases."]
    pub effect: BalanceEffect,
    #[doc = r" Positive amount at the asset's catalogue precision."]
    pub amount: Amount,
    #[doc = r" The card or other instrument the source names for the leg, kept only as evidence."]
    pub instrument_ref: Option<String>,
}

impl ManagedBalanceLeg {
    #[doc = r" The accounting side of this leg."]
    #[must_use]
    pub const fn side(&self) -> EntrySide {
        match (self.effect, self.target.increases_on()) {
            (BalanceEffect::Increase, side) => side,
            (BalanceEffect::Decrease, EntrySide::Debit) => EntrySide::Credit,
            (BalanceEffect::Decrease, EntrySide::Credit) => EntrySide::Debit,
        }
    }
}

#[doc = r" Facts of one provider event as a connector reports them, before validation."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedBalanceActivityInput {
    #[doc = r" The connection that reported the event."]
    pub connection: ConnectionId,
    #[doc = r" The provider's event identifier, unique within the connection; printable ASCII."]
    pub source_event_id: String,
    #[doc = r" When the event happened, in whole seconds."]
    pub occurred_at: DateTime<Utc>,
    #[doc = r" The one asset every leg is denominated in."]
    pub asset: AssetId,
    #[doc = r" The provider's description, kept as evidence."]
    pub description: Option<String>,
    #[doc = r" Two to [`MAX_LEGS`] legs whose debits equal their credits."]
    pub legs: Vec<ManagedBalanceLeg>,
}

#[doc = r" A validated activity; its legs are kept in leg-identifier order."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedBalanceActivity {
    facts: ManagedBalanceActivityInput,
}

impl ManagedBalanceActivity {
    #[doc = r" Validates an activity against the catalogue precision of its asset."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`ManagedBalanceError`] for an invalid or oversized identifier or category,"]
    #[doc = r" a sub-second time, a leg count outside 2 to [`MAX_LEGS`], a duplicate leg, a zero"]
    #[doc = r" amount or one at another precision than `asset_precision`, no managed-account leg,"]
    #[doc = r" more than one transfer-clearing leg, or debits that differ from credits."]
    pub fn try_new(
        mut facts: ManagedBalanceActivityInput,
        asset_precision: u8,
    ) -> Result<Self, ManagedBalanceError> {
        identifier(
            &facts.source_event_id,
            "source_event_id",
            MAX_SOURCE_ID_BYTES,
        )?;
        if facts.occurred_at.timestamp_subsec_nanos() != 0 {
            return Err(ManagedBalanceError::SubsecondTime);
        }
        if facts
            .description
            .as_ref()
            .is_some_and(|text| text.len() > MAX_DESCRIPTION_BYTES)
        {
            return Err(ManagedBalanceError::Description);
        }
        if !(2..=MAX_LEGS).contains(&facts.legs.len()) {
            return Err(ManagedBalanceError::LegCount(facts.legs.len()));
        }
        for leg in &facts.legs {
            validate_leg(leg, asset_precision)?;
        }
        facts.legs.sort_by(|left, right| left.id.cmp(&right.id));
        if let Some(repeated) = facts
            .legs
            .iter()
            .zip(facts.legs.iter().skip(1))
            .find_map(|(left, right)| (left.id == right.id).then_some(&left.id))
        {
            return Err(ManagedBalanceError::DuplicateLeg(repeated.clone()));
        }
        validate_shape(&facts.legs)?;
        validate_balance(&facts.legs, asset_precision)?;
        Ok(Self { facts })
    }

    #[doc = r" Returns the validated facts."]
    #[must_use]
    pub const fn facts(&self) -> &ManagedBalanceActivityInput {
        &self.facts
    }

    #[doc = r" Returns the connection that reported the event."]
    #[must_use]
    pub const fn connection(&self) -> ConnectionId {
        self.facts.connection
    }

    #[doc = r" Returns the provider's event identifier."]
    #[must_use]
    pub fn source_event_id(&self) -> &str {
        &self.facts.source_event_id
    }

    #[doc = r" Returns when the event happened."]
    #[must_use]
    pub const fn occurred_at(&self) -> DateTime<Utc> {
        self.facts.occurred_at
    }

    #[doc = r" Returns the asset of every leg."]
    #[must_use]
    pub const fn asset(&self) -> AssetId {
        self.facts.asset
    }

    #[doc = r" Returns the legs in leg-identifier order."]
    #[must_use]
    pub fn legs(&self) -> &[ManagedBalanceLeg] {
        &self.facts.legs
    }

    #[doc = r" Returns the transfer-clearing leg and its link key, if the activity has one."]
    #[must_use]
    pub fn clearing(&self) -> Option<(&ManagedBalanceLeg, &str)> {
        self.facts.legs.iter().find_map(|leg| match &leg.target {
            ManagedLegTarget::TransferClearing { link_key } => Some((leg, link_key.as_str())),
            ManagedLegTarget::ManagedAccount { .. }
            | ManagedLegTarget::Income { .. }
            | ManagedLegTarget::Expense { .. }
            | ManagedLegTarget::Fee { .. }
            | ManagedLegTarget::Unclassified { .. } => None,
        })
    }
}

fn identifier(
    value: &str,
    field: &'static str,
    max_bytes: usize,
) -> Result<(), ManagedBalanceError> {
    if value.is_empty()
        || value.len() > max_bytes
        || !value.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err(ManagedBalanceError::Identifier { field, max_bytes });
    }
    Ok(())
}

fn category(value: Option<&str>) -> Result<(), ManagedBalanceError> {
    let Some(value) = value else {
        return Ok(());
    };
    if value.is_empty()
        || value.len() > MAX_CATEGORY_BYTES
        || !value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-' | b'.')
        })
    {
        return Err(ManagedBalanceError::Category(value.to_owned()));
    }
    Ok(())
}

fn validate_target(target: &ManagedLegTarget) -> Result<(), ManagedBalanceError> {
    match target {
        ManagedLegTarget::ManagedAccount { provider_key, .. } => {
            identifier(provider_key, "provider_key", MAX_INSTRUMENT_KEY_BYTES)
        }
        ManagedLegTarget::Income { category: value }
        | ManagedLegTarget::Expense { category: value }
        | ManagedLegTarget::Fee { category: value } => category(value.as_deref()),
        ManagedLegTarget::TransferClearing { link_key } => {
            identifier(link_key, "link_key", MAX_LINK_KEY_BYTES)
        }
        ManagedLegTarget::Unclassified { source_kind, .. } => {
            source_kind.as_deref().map_or(Ok(()), |kind| {
                identifier(kind, "source_kind", MAX_SOURCE_TEXT_BYTES)
            })
        }
    }
}

fn validate_leg(leg: &ManagedBalanceLeg, asset_precision: u8) -> Result<(), ManagedBalanceError> {
    identifier(&leg.id, "leg id", MAX_LEG_ID_BYTES)?;
    validate_target(&leg.target)?;
    if let Some(reference) = &leg.instrument_ref {
        identifier(reference, "instrument_ref", MAX_SOURCE_TEXT_BYTES)?;
    }
    if leg.amount.value().is_zero() {
        return Err(ManagedBalanceError::ZeroAmount {
            leg: leg.id.clone(),
        });
    }
    if leg.amount.precision() != asset_precision {
        return Err(ManagedBalanceError::Precision {
            leg: leg.id.clone(),
            actual: leg.amount.precision(),
            expected: asset_precision,
        });
    }
    Ok(())
}

fn validate_shape(legs: &[ManagedBalanceLeg]) -> Result<(), ManagedBalanceError> {
    if !legs
        .iter()
        .any(|leg| matches!(leg.target, ManagedLegTarget::ManagedAccount { .. }))
    {
        return Err(ManagedBalanceError::MissingManagedAccount);
    }
    let clearing = legs
        .iter()
        .filter(|leg| matches!(leg.target, ManagedLegTarget::TransferClearing { .. }))
        .count();
    if clearing > 1 {
        return Err(ManagedBalanceError::MultipleClearingLegs);
    }
    Ok(())
}

fn validate_balance(legs: &[ManagedBalanceLeg], precision: u8) -> Result<(), ManagedBalanceError> {
    let mut debits = Amount::zero(precision)?;
    let mut credits = Amount::zero(precision)?;
    for leg in legs {
        match leg.side() {
            EntrySide::Debit => debits = debits.checked_add(leg.amount)?,
            EntrySide::Credit => credits = credits.checked_add(leg.amount)?,
        }
    }
    if debits != credits {
        return Err(ManagedBalanceError::Unbalanced { debits, credits });
    }
    Ok(())
}

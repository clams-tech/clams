#![doc = r" A user's designation of the acquisition lots one disposal leg consumes."]

use clams_ledger::Amount;

use super::PolicyError;
use crate::EventId;
use crate::realized_gains::DisposalLeg;

#[doc = r" The most acquisition lots one designation may name."]
pub const MAX_DESIGNATED_LOTS: usize = 1_000;

#[doc = r" The acquisition lots, and the satoshis of each, that one disposal leg consumes."]
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Designation {
    disposal: EventId,
    leg: DisposalLeg,
    lots: Vec<(EventId, Amount)>,
}

impl Designation {
    #[doc = r" Validates distinct lots with positive satoshi quantities at precision three."]
    #[doc = r" Whether the lots exist and suffice is only known when the disposal is processed."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`PolicyError::InvalidDesignation`] naming what is wrong."]
    pub fn try_new(
        disposal: EventId,
        leg: DisposalLeg,
        lots: Vec<(EventId, Amount)>,
    ) -> Result<Self, PolicyError> {
        if lots.is_empty() || lots.len() > MAX_DESIGNATED_LOTS {
            return Err(PolicyError::InvalidDesignation(
                "a designation names between 1 and 1000 acquisition lots",
            ));
        }
        for (index, (lot, quantity)) in lots.iter().enumerate() {
            if quantity.precision() != 3 || quantity.value().is_zero() {
                return Err(PolicyError::InvalidDesignation(
                    "each designated quantity is a positive number of satoshis with at most three decimals",
                ));
            }
            if lots.iter().take(index).any(|(other, _)| other == lot) {
                return Err(PolicyError::InvalidDesignation(
                    "each acquisition lot appears once in a designation",
                ));
            }
        }
        Ok(Self {
            disposal,
            leg,
            lots,
        })
    }

    #[doc = r" Generated disposal lot identity the designation applies to."]
    #[must_use]
    pub const fn disposal(&self) -> &EventId {
        &self.disposal
    }

    #[doc = r" Principal or fee leg of that disposal."]
    #[must_use]
    pub const fn leg(&self) -> DisposalLeg {
        self.leg
    }

    #[doc = r" Acquisition lot identities and the quantity taken from each, in consumption order."]
    #[must_use]
    pub fn lots(&self) -> &[(EventId, Amount)] {
        &self.lots
    }
}

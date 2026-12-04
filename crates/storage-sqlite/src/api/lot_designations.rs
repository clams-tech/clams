#![doc = "User designations of the acquisition lots one disposal leg consumes under specific identification."]

use clams_ledger::{Amount, Timestamp};

#[doc = "Principal or fee leg of a disposal."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum DesignationLeg {
    #[doc = "Principal asset sent or paid out."]
    Principal,
    #[doc = "Fee of the same event."]
    Fee,
}

impl DesignationLeg {
    #[doc = "Stored lowercase name."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Principal => "principal",
            Self::Fee => "fee",
        }
    }

    pub(crate) fn decode(text: &str) -> Option<Self> {
        [Self::Principal, Self::Fee]
            .into_iter()
            .find(|leg| leg.as_str() == text)
    }
}

#[doc = "One designated acquisition lot and the exact asset quantity taken from it."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DesignatedLot {
    #[doc = "Generated acquisition lot identity as realized-gains rows report it."]
    pub acquisition_lot_id: String,
    #[doc = "Positive exact asset quantity taken from that lot."]
    pub quantity: Amount,
}

#[doc = "The acquisition lots, in consumption order, that one disposal leg consumes."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LotDesignation {
    #[doc = "Generated disposal lot identity as realized-gains rows report it."]
    pub disposal_lot_id: String,
    #[doc = "Principal or fee leg."]
    pub leg: DesignationLeg,
    #[doc = "Distinct designated lots in consumption order."]
    pub lots: Vec<DesignatedLot>,
    #[doc = "When the user recorded this designation; setting it again records the new time."]
    pub designated_at: Timestamp,
}

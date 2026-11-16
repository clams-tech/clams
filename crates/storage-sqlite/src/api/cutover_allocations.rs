#![doc = "User allocations of acquisition lots to one custody at a gains policy change from pool scope to custody scope."]

use clams_ledger::{DateTime, Utc};

use super::lot_designations::DesignatedLot;

#[doc = "The acquisition lots, in application order, one custody receives at the policy change taking effect at `effective_from`."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CutoverAllocation {
    #[doc = "Instant the saved gains policy change takes effect."]
    pub effective_from: DateTime<Utc>,
    #[doc = "Lot custody identity: the owned account's connection and account, as `CONNECTION_ID:ACCOUNT_ID`."]
    pub custody_id: String,
    #[doc = "Distinct acquisition lots and the millisatoshis allocated from each, in application order."]
    pub lots: Vec<DesignatedLot>,
}

#![doc = r" The fold's record of lot events in causal order, for replay under a gains policy."]

use clams_ledger::Amount;

use super::Disposed;
use crate::{Acquisition, CustodyId, EventKey, TransferId};

#[doc = r" One lot event the fold applied, as a gains ledger replays it."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoldEvent {
    #[doc = r" A new lot, including unknown-basis inventory for unfunded spends."]
    Acquired(Acquisition),
    #[doc = r" A principal or fee disposal leg with the journal's own proceeds."]
    Disposed(Disposed),
    #[doc = r" Bitcoin credited from one owned custody to another within one journal."]
    Moved {
        #[doc = r" The spending event."]
        key: EventKey,
        #[doc = r" Spending custody."]
        from: CustodyId,
        #[doc = r" Credited custody."]
        to: CustodyId,
        #[doc = r" Satoshis moved."]
        quantity: Amount,
    },
    #[doc = r" A linked transfer's principal leaving its departure custody."]
    Departed {
        #[doc = r" The departure endpoint."]
        key: EventKey,
        #[doc = r" Transfer identity the arrival names."]
        transfer: TransferId,
        #[doc = r" Departure custody."]
        from: CustodyId,
        #[doc = r" Principal satoshis."]
        quantity: Amount,
    },
    #[doc = r" A linked transfer's principal reaching its arrival custody."]
    Arrived {
        #[doc = r" The arrival endpoint."]
        key: EventKey,
        #[doc = r" Transfer identity."]
        transfer: TransferId,
        #[doc = r" Arrival custody."]
        to: CustodyId,
    },
}

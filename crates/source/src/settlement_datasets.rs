#![doc = r" Lightning settlement datasets used by the current journal replay profile."]

use crate::DatasetKind;

#[doc = r" Core Lightning settlement datasets."]
pub const CORE_LN_SETTLEMENT_DATASETS: [DatasetKind; 3] = [
    DatasetKind::Invoices,
    DatasetKind::Forwards,
    DatasetKind::Payments,
];

#[doc = r" LND settlement datasets."]
pub const LND_SETTLEMENT_DATASETS: [DatasetKind; 3] = [
    DatasetKind::Invoices,
    DatasetKind::Payments,
    DatasetKind::Forwards,
];

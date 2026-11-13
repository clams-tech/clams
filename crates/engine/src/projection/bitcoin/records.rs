#![doc = r" Typed access to the record kinds of one retained Bitcoin transaction group."]

use clams_bitcoin::archive::{
    BitcoinArchiveRecord, BitcoinArchiveScope, ClosingApplicationInput, FundingApplicationInput,
};

#[doc = r" Whether `candidate` names the canonical transaction ID `txid`; hex digits compare"]
#[doc = r" without case because a transaction ID has one lowercase canonical form."]
pub(in crate::projection) fn targets_txid(candidate: &str, txid: &str) -> bool {
    candidate.eq_ignore_ascii_case(txid)
}

pub(in crate::projection) fn scope(record: &BitcoinArchiveRecord) -> Option<&BitcoinArchiveScope> {
    if let BitcoinArchiveRecord::Scope(value) = record {
        Some(value)
    } else {
        None
    }
}

pub(in crate::projection) fn funding_application(
    record: &BitcoinArchiveRecord,
) -> Option<&FundingApplicationInput> {
    if let BitcoinArchiveRecord::FundingApplication(value) = record {
        Some(value)
    } else {
        None
    }
}

pub(in crate::projection) fn closing_application(
    record: &BitcoinArchiveRecord,
) -> Option<&ClosingApplicationInput> {
    if let BitcoinArchiveRecord::ClosingApplication(value) = record {
        Some(value)
    } else {
        None
    }
}

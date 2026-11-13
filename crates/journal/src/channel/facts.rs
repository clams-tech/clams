#![doc = "Channel lifecycle facts: roles, funding, closing and fees."]
use std::collections::BTreeMap;

use clams_ledger::{ConnectionId, DateTime, Utc};
use thiserror::Error;

use crate::bitcoin::{
    InputPurpose, OutPoint, OutputPurpose, Ownership, ResolvedBitcoinTransaction,
    SpecializedPurpose, Txid,
};
pub(super) use crate::lightning::SettlementLinkId;
pub use crate::lightning::{ChannelId, ChannelIdError};
mod roles;
pub use roles::ChannelParty;
pub use roles::ChannelTransaction;
pub use roles::ClaimAccounting;
pub use roles::ClaimKind;
pub use roles::FeeAllocation;
pub use roles::FeeSource;
pub use roles::FeeTreatment;
pub use roles::InputDisposition;
pub use roles::InputRole;
pub use roles::OutputDisposition;
pub use roles::OutputRole;
pub use roles::PartySide;

mod funding;
pub use funding::FundingChannel;
pub use funding::FundingParty;
pub use funding::OpeningPush;
pub use funding::PushTreatment;

mod closing;
pub use closing::ChannelClose;
pub use closing::CloseAllocation;
pub use closing::CloseKind;
pub use closing::CloseParty;

mod claim_owner_fee;
mod fees;
pub use fees::LifecycleFactsError;
use fees::validate_fee_sources;

mod validation;
use validation::PurposePolicy;
pub(crate) use validation::checked_sum;
use validation::transaction_fee;
use validation::validate_fee_allocations;
use validation::validate_input_dispositions;
use validation::validate_output_dispositions;

mod parties;
pub(crate) use parties::{PartyPair, validate_two_sides};

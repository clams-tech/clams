#![doc = r" Conservation-first planning for normalized channel lifecycle facts."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{Amount, AssetId, ConnectionId, EntrySide, IdError, JournalId, LineId};
use thiserror::Error;

use crate::{AccountRole, JournalPlan, PostingIntent, bitcoin::OutPoint};

use super::facts::{PartyPair, checked_sum, validate_two_sides};
use super::identity::{
    CloseAggregateIdentity, CloseOutputIdentity, LifecycleJournal, canonical_pushes,
    close_aggregate_line_stem, close_fee_line_stem, close_output_line_stem, fee_line_stem,
    journal_value, push_journal, push_line_stem, shared_claim_output_line_stem,
};
use super::{
    ChannelClose, ChannelId, ChannelParty, ChannelTransaction, CloseAllocation, CloseKind,
    FeeAllocation, FeeSource, FeeTreatment, FundingChannel, FundingParty, InputDisposition,
    InputRole, LifecycleFactsError, NodeWalletFundingTime, OutputDisposition, OutputRole,
    PartySide, PushTreatment,
};

pub(super) type ValidatedFundingChannel<'a> = (&'a FundingChannel, PartyPair<'a, FundingParty>);

mod outcomes;
pub use outcomes::ChannelPlanError;
pub use outcomes::ChannelPlanOutcome;
pub use outcomes::ChannelReviewReason;
pub use outcomes::ChannelSkipReason;

mod opening;
pub use opening::plan_channel_funding;
pub use opening::plan_node_wallet_channel_funding;

mod close;
pub use close::plan_channel_close;

mod preflight;
use preflight::preflight;

mod opening_validation;
use opening_validation::validate_funding_batch;
use opening_validation::validate_funding_channel;
use opening_validation::validate_open_wallet_nets;

mod opening_claims;
mod opening_postings;
use opening_postings::add_open_fee_postings;
use opening_postings::plan_pushes;
use opening_postings::received_push_postings;

mod received_push;
pub use received_push::{NodeWalletReceivedPush, plan_node_wallet_received_push};

mod close_validation;
use close_validation::validate_close;

mod accounting;
use accounting::ChannelPosting;
use accounting::add;
use accounting::compare_wallet_nets;
use accounting::intent;
use accounting::plan;
use accounting::sats_to_msats;
use accounting::whole_fee_sats;
use accounting::{add_signed, negative_sats};

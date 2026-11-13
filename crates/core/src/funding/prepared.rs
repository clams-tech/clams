#![doc = r" Immutable validated source handoff shared by journal and inventory composition."]
use super::{FundingFailure, FundingReview};
use clams_journal::{
    JournalEnvelope, JournalOrigin, JournalPlan, JournalizeError, apply_account_rules,
    channel::{ChannelSkipReason, ChannelTransaction, FundingChannel},
    rules::AccountRules,
};

#[doc = r" Complete checked funding source, independent of account labels and choices."]
#[doc = r""]
#[doc = r" Private fields prevent callers bypassing protocol, spend, role, fee and"]
#[doc = r" conservation validation. Equality compares the validated transaction, channels,"]
#[doc = r" plans, origin and asset. Ownership is the normalized transaction-local result,"]
#[doc = r" not an unrelated index."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedFunding {
    transaction: ChannelTransaction,
    channels: Vec<FundingChannel>,
    plans: Vec<JournalPlan>,
    origin: JournalOrigin,
    bitcoin_asset: clams_ledger::AssetId,
}

impl PreparedFunding {
    pub(super) const fn new(
        transaction: ChannelTransaction,
        channels: Vec<FundingChannel>,
        plans: Vec<JournalPlan>,
        origin: JournalOrigin,
        bitcoin_asset: clams_ledger::AssetId,
    ) -> Self {
        Self {
            transaction,
            channels,
            plans,
            origin,
            bitcoin_asset,
        }
    }

    #[doc = r" Bitcoin asset identity used for every validated funding plan."]
    #[must_use]
    pub const fn bitcoin_asset(&self) -> clams_ledger::AssetId {
        self.bitcoin_asset
    }

    #[doc = r" Complete validated transaction roles, ownership, amounts and fee shares."]
    #[must_use]
    pub const fn transaction(&self) -> &ChannelTransaction {
        &self.transaction
    }

    #[doc = r" All verified channel openings in the transaction, with exact economics."]
    #[must_use]
    pub fn channels(&self) -> &[FundingChannel] {
        &self.channels
    }

    #[doc = r" Shared channel planner output, before account assignment."]
    #[must_use]
    pub fn plans(&self) -> &[JournalPlan] {
        &self.plans
    }

    #[doc = r" Canonical transaction source identity."]
    #[must_use]
    pub const fn origin(&self) -> &JournalOrigin {
        &self.origin
    }

    #[doc = r" Applies account choices atomically without reinterpreting source facts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the account-mapping error; no partial journals escape."]
    pub fn journalize(
        &self,
        rules: &AccountRules,
    ) -> Result<Vec<JournalEnvelope>, JournalizeError> {
        self.plans
            .iter()
            .map(|plan| {
                apply_account_rules(plan, rules)
                    .map(|activity| activity.into_envelope(self.origin.clone()))
            })
            .collect()
    }
}

#[doc = r" Preparation result; no accounts are consulted at this boundary."]
#[derive(Debug)]
pub enum FundingPreparationDisposition {
    #[doc = r" Every channel and transaction-wide conservation check succeeded."]
    Prepared(Box<PreparedFunding>),
    #[doc = r" No owned accounting activity exists."]
    Skipped(ChannelSkipReason),
    #[doc = r" Bounded evidence requires review; no prepared value is returned."]
    NeedsReview(FundingReview),
    #[doc = r" Invalid evidence; no prepared value is returned."]
    Failed(FundingFailure),
}

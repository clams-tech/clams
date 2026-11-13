#![doc = r" Compose pure interpretation, configurable account mapping, and ledger validation."]

use clams_ledger::{
    AssetId, ConnectionId, JournalError, JournalGroup, JournalId, LineId, Posting, PostingRole,
};
use thiserror::Error;

use crate::{
    AccountRole, ActivityKind, JournalPlan,
    bitcoin::{
        PlanError, PlanOutcome, ResolvedBitcoinTransaction, ReviewReason, SkipReason,
        plan_bitcoin_transaction,
    },
    lightning::{
        LightningGroupKey, LightningPlanError, LightningReconcileOutcome, LightningReviewReason,
        LightningSkipReason, ObservedPaymentPart, ResolvedLightningActivity, SettledForward,
        SettledInvoice, SettledPayment, plan_lightning_activity, plan_observed_payment_part,
        reconcile_lightning,
    },
    rules::{AccountDecision, AccountRules, RulesError},
};

mod mapping;
pub use mapping::JournalizeError;
pub use mapping::JournalizeOutcome;
pub use mapping::JournalizedActivity;
pub use mapping::LightningJournalizeOutcome;
pub use mapping::PostingMapping;
pub use mapping::apply_account_rules;
pub use mapping::journalize_bitcoin_transaction;
pub use mapping::journalize_lightning;
pub use mapping::journalize_lightning_activity;
pub use mapping::journalize_observed_payment_part;

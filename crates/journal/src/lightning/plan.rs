#![doc = r" Pure planning of source-native settled Lightning activity."]

use clams_ledger::{Amount, AssetId, ConnectionId, EntrySide, IdError, LineId};
use thiserror::Error;

use crate::{AccountRole, JournalPlan, PostingIntent};

use super::{
    LightningActivity, ResolvedLightningActivity, SettledForward, SettledInvoice, SettledPayment,
    SettlementAssetLocation, SettlementAttribution,
};

mod dispatch;
pub use dispatch::LightningPlanError;
pub use dispatch::plan_lightning_activity;

mod observed_payment_part;
pub use observed_payment_part::plan_observed_payment_part;

mod postings;
use postings::add_external_invoice_credits;
use postings::add_invoice_debits;
use postings::asset_role;
use postings::attribution_role;
use postings::htlc_prefix;
use postings::intent;
use postings::msats_sum;
use postings::plan_forward;

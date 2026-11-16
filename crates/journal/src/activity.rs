#![doc = r" Account-independent results of interpreting wallet facts."]

use std::{fmt, str::FromStr};

use clams_ledger::{
    Amount, AssetId, ConnectionId, DateTime, EntrySide, Instrument, JournalId, LineId, Utc,
};
use thiserror::Error;
mod categories;
pub use categories::{
    BitcoinActivityKind, ChannelActivityKind, LightningActivityKind, LiquidActivityKind,
    ManagedActivityKind,
};
mod kinds;
pub use kinds::{AccountRole, ActivityKind, ActivityKindError, ManagedHolding};

mod postings;
pub use postings::JournalPlan;
pub use postings::PostingIntent;

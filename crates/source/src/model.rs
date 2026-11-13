#![doc = "Source record model: entities, exact amounts and normalization output."]
use std::ops::Deref;

use clams_ledger::Amount;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use thiserror::Error;

mod entities;
mod exact_amount;
mod normalization;
mod payload;
mod source;

pub use entities::{AttributionRole, EntityKind, EntityStatus};
pub use exact_amount::ExactAmount;
pub use normalization::{BitcoinNetwork, NormalizationContext, NormalizationVersion};
pub use payload::{OriginalPayload, RecordEncoding, SourceOrdering, SourceVersion};
pub use source::{DatasetKind, SourceProtocol, Timestamp, TimestampError};

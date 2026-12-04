#![doc = r" Journal artifact descriptors, coverage, dirty units and their errors."]

use std::fmt;

use clams_ledger::{IdError, JournalError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod descriptor;
mod errors;
mod units;

pub use descriptor::{ArtifactCoverage, ArtifactDescriptor, ArtifactLimits, ArtifactVersions};
pub use errors::{ArtifactAmountError, ArtifactDataError, ArtifactError, ArtifactReadError};
use errors::{validate_artifact_id, validate_label};
pub use units::{ArtifactReadSummary, DirtyUnits, SourceContext, UnitIssue};

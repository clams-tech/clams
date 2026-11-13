#![doc = r" Public diagnostics model: run identity, capture kinds, states and labels."]
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

mod reason;

pub use reason::{
    CollectionReason, InspectionReason, ProcessReason, Reason, RetentionReason, SafetyReason,
};

#[doc = r" The maximum number of selected data roots accepted by a capture request."]
pub const MAX_SELECTED_ROOTS: usize = 16;

#[doc = r" A path-safe, lowercase hexadecimal run identity."]
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(transparent)]
pub struct RunId(String);

impl RunId {
    #[doc = r" Creates a random version-four run identity."]
    #[must_use]
    pub fn new_v4() -> Self {
        Self(Uuid::new_v4().simple().to_string())
    }

    #[doc = r" Parses exactly 32 lowercase hexadecimal characters."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns `RunIdParseError` when the input is not a canonical run identity."]
    pub fn parse(value: &str) -> Result<Self, RunIdParseError> {
        if value.len() != 32
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return Err(RunIdParseError);
        }
        Ok(Self(value.to_owned()))
    }

    #[doc = r" Returns the canonical run identity text."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RunId {
    type Error = RunIdParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl<'de> Deserialize<'de> for RunId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::try_from(value).map_err(serde::de::Error::custom)
    }
}

impl fmt::Display for RunId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[doc = r" A bounded error returned when a run identity is not canonical."]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RunIdParseError;

impl fmt::Display for RunIdParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("run id must be 32 lowercase hexadecimal characters")
    }
}

impl std::error::Error for RunIdParseError {}

#[doc = r" The bounded type of diagnostic collection requested for one run."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureKind {
    #[doc = r" Structured operation-trace capture."]
    Trace,
    #[doc = r" Local CPU and resident-memory sample capture."]
    ResourceSampling,
}

impl CaptureKind {
    #[doc = r" Returns the stable safe label used in status output."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::ResourceSampling => "resource_sampling",
        }
    }
}

#[doc = r" A Clams operation allowed in diagnostic events and summaries."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    #[doc = r" CLI command dispatch and lifecycle."]
    CliCommand,
    #[doc = r" A selected connection synchronization workflow."]
    ConnectionSync,
    #[doc = r" A provider fetch within a workflow."]
    ProviderFetch,
    #[doc = r" A data-ingest workflow."]
    Ingest,
    #[doc = r" A SQLite commit boundary."]
    SqliteCommit,
}

impl Operation {
    #[doc = r" Returns the stable safe label used in diagnostic artifacts."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CliCommand => "cli_command",
            Self::ConnectionSync => "connection_sync",
            Self::ProviderFetch => "provider_fetch",
            Self::Ingest => "ingest",
            Self::SqliteCommit => "sqlite_commit",
        }
    }
}

#[doc = r" A measured stage within a diagnostic operation."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[doc = r" Dispatch or operation setup."]
    Dispatch,
    #[doc = r" Provider or source sync."]
    Acquire,
    #[doc = r" Decode or parse work."]
    Decode,
    #[doc = r" Preparation before publication or commit."]
    Prepare,
    #[doc = r" Durable commit boundary."]
    Commit,
    #[doc = r" Retry work from an existing typed retry fact."]
    Retry,
    #[doc = r" Explicit application-owned wait boundary."]
    Wait,
}

impl Stage {
    #[doc = r" Returns the stable safe label used in diagnostic artifacts."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dispatch => "dispatch",
            Self::Acquire => "acquire",
            Self::Decode => "decode",
            Self::Prepare => "prepare",
            Self::Commit => "commit",
            Self::Retry => "retry",
            Self::Wait => "wait",
        }
    }
}

#[doc = r" An outcome class that does not contain user data or error details."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    #[doc = r" Operation completed successfully."]
    Succeeded,
    #[doc = r" Operation completed with partial results."]
    Partial,
    #[doc = r" Operation failed."]
    Failed,
    #[doc = r" Operation was cancelled."]
    Cancelled,
    #[doc = r" Operation or evidence is incomplete."]
    Incomplete,
}

impl Outcome {
    #[doc = r" Returns the stable safe label used in diagnostic artifacts."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Incomplete => "incomplete",
        }
    }
}

#[doc = r" A statically allowlisted provider fact."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    #[doc = r" The Esplora provider."]
    Esplora,
    #[doc = r" An Electrum server."]
    Electrum,
    #[doc = r" A Bitcoin Core JSON-RPC node."]
    BitcoinRpc,
}

impl Provider {
    #[doc = r" Returns the stable safe label used in diagnostic artifacts."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Esplora => "esplora",
            Self::Electrum => "electrum",
            Self::BitcoinRpc => "bitcoin_rpc",
        }
    }
}

#[doc = r" The source whose resource values were sampled by a local developer tool."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SampleSource {
    #[doc = r" The child process being measured."]
    Target,
    #[doc = r" The local sampling wrapper process."]
    Wrapper,
}

impl SampleSource {
    #[doc = r" Returns the stable safe label used in diagnostic artifacts."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Target => "target",
            Self::Wrapper => "wrapper",
        }
    }
}

#[doc = r" The state written to a run manifest and returned by bounded inspection."]
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureState {
    #[doc = r" Writer created initial state but has not finalized the run."]
    Collecting,
    #[doc = r" All required artifacts were finalized without recorded loss."]
    Complete,
    #[doc = r" Artifacts or collection are incomplete."]
    Incomplete,
    #[doc = r" Capture request was refused by safety or retention policy."]
    Refused,
    #[doc = r" Required status could not be safely obtained."]
    Unavailable,
}

impl CaptureState {
    #[doc = r" Returns the stable safe label used in status output."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Collecting => "collecting",
            Self::Complete => "complete",
            Self::Incomplete => "incomplete",
            Self::Refused => "refused",
            Self::Unavailable => "unavailable",
        }
    }
}

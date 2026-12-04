#![doc = r" Shared CLI result and output types, and the storage-facing commands."]

mod root;

use std::error::Error;
use std::num::NonZeroU32;

use serde_json::Value;

use crate::args::storage::{BackupArgs, RestoreArgs};

pub(crate) type CliResult<T> = Result<T, Box<dyn Error>>;

pub(crate) fn page_limit(rows: u32) -> CliResult<clams_engine::api::PageLimit> {
    let rows = NonZeroU32::new(rows).ok_or("page limit must be greater than zero")?;
    Ok(clams_engine::api::PageLimit::new(rows)?)
}

pub(crate) struct Output {
    pub message: String,
    pub value: Value,
    pub exit_code: u8,
    #[doc = r" A failure written to stderr; human output then prints nothing on stdout."]
    pub failure: Option<Box<dyn Error>>,
    #[doc = r" The primary bytes were already written to stdout, so the status goes to stderr."]
    pub status_on_stderr: bool,
    pub outcome: CommandOutcome,
    #[doc = r" The command failed in a way the user cannot fix, so they are told how to attach logs."]
    pub report_hint: bool,
    #[doc = r" The command already streamed its result to stdout, so neither message nor value is printed."]
    pub streamed: bool,
}

#[doc = r" How a command ended, as written on its log finish line."]
#[derive(Clone, Copy)]
pub(crate) enum CommandOutcome {
    Succeeded,
    Partial,
    Failed,
    Cancelled,
}

impl CommandOutcome {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

pub(crate) fn output(
    message: impl Into<String>,
    value: impl serde::Serialize,
) -> CliResult<Output> {
    Ok(Output {
        message: message.into(),
        value: serde_json::to_value(value)?,
        exit_code: 0,
        failure: None,
        status_on_stderr: false,
        outcome: CommandOutcome::Succeeded,
        report_hint: false,
        streamed: false,
    })
}

#[doc = r" Builds the output of a command whose result is one record."]
#[doc = r""]
#[doc = r" Under `--plain` the human message is replaced by the record's fields as key/value lines."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the serialization error of a value that cannot be encoded as JSON."]
pub(crate) fn record_output(
    message: impl Into<String>,
    value: impl serde::Serialize,
) -> CliResult<Output> {
    let mut result = output(message, value)?;
    if crate::presentation::plain() {
        result.message = crate::presentation::plain_record(&result.value);
    }
    Ok(result)
}

pub(crate) fn backup(
    args: BackupArgs,
    cancellation: &clams_engine::CancellationToken,
) -> CliResult<Output> {
    root::backup(args, cancellation)
}

pub(crate) fn restore(
    args: RestoreArgs,
    cancellation: &clams_engine::CancellationToken,
) -> CliResult<Output> {
    root::restore(args, cancellation)
}

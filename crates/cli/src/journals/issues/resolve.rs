#![doc = "Reads one explicit policy choice and presents the atomic issue-resolution result."]

use clams_engine::{Engine, IssueResolution as PolicyChoice, WriteMode};
use serde_json::json;
use std::path::Path;

use crate::{
    args::journals::ResolveIssueArgs,
    connection::config_file,
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

pub(super) fn run(engine: &mut Engine, args: &ResolveIssueArgs) -> CliResult<Output> {
    let resolution = choice(args)?;
    let mode = if args.dry_run {
        WriteMode::DryRun
    } else {
        WriteMode::Apply
    };
    let (revision, changed) = engine.resolve_issue(&args.issue, &resolution, mode)?;
    let status = if args.dry_run {
        WriteStatus::DryRun {
            would_change: changed,
        }
    } else {
        WriteStatus::committed(changed)
    };
    let current = if args.dry_run { "current " } else { "" };
    let next = (!args.dry_run && changed).then_some("clams journals process");
    record_output(
        format!(
            "{} --{} choice; would change: {changed}; {current}policy revision {}; run journals process to refresh accounting",
            status.as_str(),
            resolution.flag(),
            revision.0
        ),
        status.with(json!({
            "schema": "clams.journals-issues-resolve.v1",
            "revision": revision,
            "change": resolution,
            "next_command": next,
        })),
    )
}

#[doc = "The one remedy flag clap's required, exclusive `remedy` group admits."]
fn choice(args: &ResolveIssueArgs) -> CliResult<PolicyChoice> {
    Ok(if let Some(owned) = args.owned {
        PolicyChoice::Ownership(owned)
    } else if let Some(purpose) = args.purpose {
        PolicyChoice::Purpose(purpose.into())
    } else if let Some(complete) = args.complete {
        PolicyChoice::ChannelCoverage(complete)
    } else if let Some(file) = &args.spend_set {
        PolicyChoice::SpendSet(read(file, "spend-set")?)
    } else if let Some(file) = &args.allocation {
        PolicyChoice::Allocation(read(file, "allocation")?)
    } else {
        return Err("supply one remedy flag; see journals issues resolve --help".into());
    })
}

fn read<T: serde::de::DeserializeOwned>(file: &Path, input: &str) -> CliResult<T> {
    let bytes =
        config_file::read_bytes(file, "policy assertion", config_file::MAX_POLICY_FILE_BYTES)?;
    crate::config::decode(
        &bytes,
        "policy assertion",
        &["journals", "issues", "resolve"],
        Some(input),
    )
}

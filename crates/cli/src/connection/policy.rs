#![doc = r" Get and replace a connection's optional accounting choices."]

use clams_engine::api::connection_policy::ConnectionPolicy;
use serde_json::json;

use super::{config_file, selector};
use crate::{
    args::connection::policy::{GetPolicyArgs, PolicyArgs, PolicyCommand, SetPolicyArgs},
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

#[doc = "The versioned JSON schema name of a `connection policy get` result."]
const GET_SCHEMA: &str = "clams.connection-policy-get.v1";

pub(super) fn run(args: PolicyArgs) -> CliResult<Output> {
    match args.command {
        PolicyCommand::Get(args) => get(&args),
        PolicyCommand::Set(args) => set(&args),
    }
}

fn get(args: &GetPolicyArgs) -> CliResult<Output> {
    let engine = crate::book::open()?;
    let connection_id = selector::resolve_connection(&engine, &args.connection)?;
    let stored = engine.read()?.connection_policy(connection_id)?;
    let Some(stored) = stored else {
        return record_output(
            format!("No policy is stored for connection {connection_id}"),
            json!({
                "schema": GET_SCHEMA,
                "connection_id": connection_id.to_string(),
                "revision": null,
                "policy": null,
            }),
        );
    };
    let policy = serde_json::to_value(&stored.policy)?;
    record_output(
        format!(
            "Policy revision {} for connection {connection_id}:\n{}",
            stored.revision.0,
            crate::presentation::format_json(&policy)?
        ),
        json!({
            "schema": GET_SCHEMA,
            "connection_id": connection_id.to_string(),
            "revision": stored.revision,
            "policy": policy,
        }),
    )
}

fn set(args: &SetPolicyArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let connection_id = selector::resolve_connection(&engine, &args.connection)?;
    let bytes = config_file::read_bytes(
        &args.policy_file,
        "connection policy",
        config_file::MAX_POLICY_FILE_BYTES,
    )?;
    let policy: ConnectionPolicy = crate::config::decode(
        &bytes,
        "connection policy",
        &["connection", "policy", "set"],
        None,
    )?;
    let (revision, changed) = if args.dry_run {
        engine.preview_connection_policy(connection_id, &policy)?
    } else {
        engine.set_connection_policy(connection_id, &policy)?
    };
    let status = if args.dry_run {
        WriteStatus::DryRun {
            would_change: changed,
        }
    } else {
        WriteStatus::committed(changed)
    };
    let message = if args.dry_run {
        format!(
            "Dry run: policy for connection {connection_id} is valid (current revision {}, would change: {changed}); nothing was written.",
            revision.0
        )
    } else if changed {
        format!(
            "Stored policy revision {} for connection {connection_id}; run `journals process` to apply it",
            revision.0
        )
    } else {
        format!(
            "Policy revision {} for connection {connection_id} already matches the file; nothing changed",
            revision.0
        )
    };
    let journals_need_reprocessing = !args.dry_run && changed;
    let next = journals_need_reprocessing.then_some("clams journals process");
    record_output(
        message,
        status.with(json!({
            "schema": "clams.connection-policy-set.v1",
            "connection_id": connection_id.to_string(),
            "revision": revision,
            "journals_need_reprocessing": journals_need_reprocessing,
            "next_command": next,
        })),
    )
}

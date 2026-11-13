#![doc = r" Get and replace a connection's optional accounting choices."]

use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_storage_sqlite::api::connection_policy::ConnectionPolicy;
use serde_json::json;

use super::{config_file, selector};
use crate::{
    args::connection::policy::{GetPolicyArgs, PolicyArgs, PolicyCommand, SetPolicyArgs},
    failure::json_context,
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
    let engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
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
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let connection_id = selector::resolve_connection(&engine, &args.connection)?;
    let bytes = config_file::read_bytes(
        &args.policy_file,
        "connection policy",
        config_file::MAX_POLICY_FILE_BYTES,
    )?;
    let policy: ConnectionPolicy = serde_json::from_slice(&bytes).map_err(json_context(
        "invalid connection policy JSON; run `connection policy set --help` for the accepted sections",
    ))?;
    let (revision, changed) = engine.set_connection_policy(connection_id, &policy)?;
    let message = if changed {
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
    record_output(
        message,
        WriteStatus::committed(changed).with(json!({
            "schema": "clams.connection-policy-set.v1",
            "connection_id": connection_id.to_string(),
            "revision": revision,
        })),
    )
}

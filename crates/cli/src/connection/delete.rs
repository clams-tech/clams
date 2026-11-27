#![doc = "Confirms connection deletion, revokes a plugin connection's saved credential first, and explains how retained user decisions remain available."]

use clams_engine::LocalEngine;
use clams_engine::connections::Revocation;
use clams_engine::plugins::InstalledPlugins;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState};
use serde_json::json;

use crate::{
    args::connection::delete::DeleteArgs,
    presentation,
    storage::{CliResult, Output, record_output},
    write_status::WriteStatus,
};

#[doc = "What revoking a plugin connection's saved credential before deletion did."]
enum Revoke {
    #[doc = "Not a plugin connection, no credential saved, or nothing is being deleted."]
    NotApplicable,
    #[doc = "The server revoked the credential."]
    Revoked,
    #[doc = "The saved key is managed by the provider."]
    ProviderManaged,
    #[doc = "The revocation failed for this reason; the connection is deleted anyway."]
    Failed(String),
}

impl Revoke {
    fn attempt(engine: &LocalEngine, id: ConnectionId) -> Self {
        let mut plugins = InstalledPlugins::new(crate::args::plugins_dir());
        match engine.revoke_plugin_credential(id, &mut plugins) {
            Ok(Revocation::Revoked) => Self::Revoked,
            Ok(Revocation::NotAuthorized) => Self::NotApplicable,
            Ok(Revocation::ProviderManaged) => Self::ProviderManaged,
            Err(error) => Self::Failed(error.to_string()),
        }
    }

    fn sentence(&self) -> String {
        match self {
            Self::NotApplicable => String::new(),
            Self::ProviderManaged => " Revoke the API key at the provider.".to_owned(),
            Self::Revoked => " Its server-side authorization was revoked.".to_owned(),
            Self::Failed(reason) => format!(
                " Its server-side authorization could not be revoked ({reason}); revoke it at the account server."
            ),
        }
    }
}

pub(super) fn run(args: &DeleteArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let id = super::selector::resolve_connection(&engine, &args.connection)?;
    presentation::confirm_removal(
        args.removal,
        &format!("deleting connection {id} and its archive"),
    )?;
    let descriptor = engine.read()?.connection_descriptor(id)?;
    let already_deleted = descriptor
        .as_ref()
        .is_some_and(|descriptor| descriptor.connection.state == ConnectionState::Deleted);
    let plugin =
        descriptor.is_some_and(|descriptor| descriptor.connection.kind == ConnectionKind::Plugin);
    let mut revoke = Revoke::NotApplicable;
    let (revision, status) = if args.removal.dry_run {
        let revision = engine.preview_connection_deletion(id)?;
        (
            revision,
            WriteStatus::DryRun {
                would_change: !already_deleted,
            },
        )
    } else {
        if plugin && !already_deleted {
            revoke = Revoke::attempt(&engine, id);
        }
        let revision = engine.delete_connection(id)?;
        (revision, WriteStatus::committed(!already_deleted))
    };
    let message = match (status, already_deleted) {
        (_, true) => format!("Connection {id} is already deleted; nothing changed."),
        (WriteStatus::DryRun { .. }, false) => {
            format!("Dry run: connection {id} can be deleted; nothing was written.")
        }
        (WriteStatus::Applied | WriteStatus::Unchanged, false) => format!(
            "Connection {id}: deleted.{} Retained user decisions are kept. Run clams journals process next; use tag orphans to inspect decisions without retained events.",
            revoke.sentence()
        ),
    };
    let (revoked, revoke_error) = match revoke {
        Revoke::NotApplicable | Revoke::ProviderManaged => (None, None),
        Revoke::Revoked => (Some(true), None),
        Revoke::Failed(reason) => (Some(false), Some(reason)),
    };
    let next = (!args.removal.dry_run && !already_deleted).then_some("clams journals process");
    record_output(
        message,
        status.with(json!({
            "schema": "clams.connection-delete.v1",
            "connection_id": id.to_string(),
            "root_revision": revision,
            "revoked": revoked,
            "revoke_error": revoke_error,
            "next_command": next,
        })),
    )
}

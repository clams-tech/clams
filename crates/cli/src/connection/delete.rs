#![doc = "Confirms connection deletion, previews user-data impact, revokes plugin credentials and explains next steps."]

use std::fmt::Write as _;

use clams_engine::LocalEngine;
use clams_engine::connections::Revocation;
use clams_engine::plugins::InstalledPlugins;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::event_metadata::ConnectionDeletionImpact;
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
    NotApplicable,
    Revoked,
    ProviderManaged,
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
    let (already_deleted, plugin, label, impact) = {
        let read = engine.read()?;
        let descriptor = read.connection_descriptor(id)?;
        let already_deleted = descriptor
            .as_ref()
            .is_some_and(|item| item.connection.state == ConnectionState::Deleted);
        let plugin = descriptor
            .as_ref()
            .is_some_and(|item| item.connection.kind == ConnectionKind::Plugin);
        let label = descriptor
            .as_ref()
            .and_then(|item| item.configuration.as_ref())
            .map(|record| record.configuration.label.clone());
        let impact = if already_deleted {
            ConnectionDeletionImpact::default()
        } else {
            read.connection_deletion_impact(id)?
        };
        (already_deleted, plugin, label, impact)
    };
    let name = display_name(label.as_deref(), id);
    if !args.removal.dry_run
        && !args.removal.yes
        && !already_deleted
        && let Some(summary) = impact_summary(&name, impact)
    {
        presentation::notice(&summary)?;
    }
    presentation::confirm_removal(
        args.removal,
        &format!("deleting connection {name} and its archive"),
    )?;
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
    let message = format_message(&name, status, already_deleted, &revoke, impact)?;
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
            "affected_metadata_events": impact.affected_metadata_events,
            "deleted_connection_policy": impact.has_connection_policy,
            "affected_transfer_links": impact.affected_transfer_links,
            "next_command": next,
        })),
    )
}

fn display_name(label: Option<&str>, id: ConnectionId) -> String {
    match label {
        Some(label) if !label.is_empty() => format!("\"{label}\" ({id})"),
        _ => id.to_string(),
    }
}

fn impact_summary(name: &str, impact: ConnectionDeletionImpact) -> Option<String> {
    if impact.affected_metadata_events == 0
        && !impact.has_connection_policy
        && impact.affected_transfer_links == 0
    {
        return None;
    }
    let mut lines = vec![format!("Deleting connection {name} will:")];
    lines.push("  - delete its synced archive and saved credentials".to_owned());
    if impact.has_connection_policy {
        lines.push("  - delete its saved connection policy".to_owned());
    }
    if impact.affected_metadata_events > 0 {
        lines.push(format!(
            "  - keep metadata on {} event(s) (notes, tags or overrides) — inspect orphaned metadata with `clams metadata list --orphaned` after `clams journals process`",
            impact.affected_metadata_events
        ));
    }
    if impact.affected_transfer_links > 0 {
        lines.push(format!(
            "  - leave {} transfer link(s) inactive after `clams journals process`",
            impact.affected_transfer_links
        ));
    }
    Some(lines.join("\n"))
}

fn format_message(
    name: &str,
    status: WriteStatus,
    already_deleted: bool,
    revoke: &Revoke,
    impact: ConnectionDeletionImpact,
) -> CliResult<String> {
    if already_deleted {
        return Ok(format!(
            "Connection {name} is already deleted; nothing changed."
        ));
    }
    if matches!(status, WriteStatus::DryRun { .. }) {
        let mut text = format!("Dry run: connection {name} can be deleted; nothing was written.");
        if let Some(summary) = impact_summary(name, impact) {
            write!(text, "\n{summary}")?;
        }
        return Ok(text);
    }
    let mut text = format!(
        "Deleted connection {name} and its archive.{} Run clams journals process next.",
        revoke.sentence()
    );
    if impact.has_connection_policy {
        text.push_str("\nIts saved connection policy was also deleted.");
    }
    if impact.affected_metadata_events > 0 {
        write!(
            text,
            "\nKept metadata on {} event(s). After `clams journals process`, inspect orphaned metadata with `clams metadata list --orphaned`.",
            impact.affected_metadata_events
        )?;
    }
    if impact.affected_transfer_links > 0 {
        write!(
            text,
            "\n{} transfer link(s) reference this connection; inspect them with `clams journals transfer list --inactive` after `clams journals process`.",
            impact.affected_transfer_links
        )?;
    }
    Ok(text)
}

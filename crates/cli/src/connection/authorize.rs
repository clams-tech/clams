#![doc = r" Plugin connection authorization: opens the plugin's page, waits for the answer and saves the issued credential; deauthorization revokes and clears it."]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use clams_engine::connections::{
    MAX_PLUGIN_SECRET_BYTES, PendingAuthorization, PluginAuthorizationError, PreviousRevocation,
    Revocation,
};
use clams_engine::plugins::InstalledPlugins;
use clams_ledger::ConnectionId;
use serde_json::json;

use crate::args::connection::authorize::{AuthorizeArgs, DeauthorizeArgs};
use crate::storage::{CliResult, CommandOutcome, Output, record_output};
use crate::write_status::WriteStatus;
use crate::{failure::context, presentation};

#[doc = r" The platform command that opens `url` in the default browser. None of them runs a shell, so"]
#[doc = r" characters such as `&` in a plugin-chosen URL are never interpreted as commands."]
fn opener(url: &str) -> Command {
    if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg(url);
        command
    } else if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", url]);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    }
}

#[doc = r" Prints an approval URL to stderr and, unless `no_open_browser`, opens it in the default"]
#[doc = r" browser; a browser that cannot be opened is reported and the printed URL still works."]
pub(crate) fn present_browser_url(
    subject: &str,
    url: &str,
    no_open_browser: bool,
) -> CliResult<()> {
    if presentation::json_mode() {
        let notice = presentation::format_json(&json!({
            "schema": "clams.browser-approval.v1",
            "subject": subject,
            "url": url,
        }))?;
        presentation::write_stderr_text(&notice)?;
    } else {
        presentation::write_stderr_text(&format!(
            "Approve {subject} in your browser at:\n  {url}\nWaiting for approval; press Ctrl-C to stop."
        ))?;
    }
    if no_open_browser {
        return Ok(());
    }
    let mut command = opener(url);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let failure = launch_browser(&mut command);
    let Some(failure) = failure else {
        return Ok(());
    };
    if !presentation::json_mode() {
        presentation::write_stderr_text(&format!(
            "Could not open a browser ({failure}); open the page above yourself."
        ))?;
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn launch_browser(command: &mut Command) -> Option<String> {
    match command.spawn() {
        Ok(_child) => None,
        Err(error) => Some(error.to_string()),
    }
}

#[cfg(any(target_os = "macos", not(unix)))]
fn launch_browser(command: &mut Command) -> Option<String> {
    match command.status() {
        Ok(status) if status.success() => None,
        Ok(status) => Some(format!("the browser opener exited with {status}")),
        Err(error) => Some(error.to_string()),
    }
}

#[doc = r" Prints the authorization page to stderr and, unless `no_open_browser`, opens it."]
fn present(pending: &PendingAuthorization, no_open_browser: bool) -> CliResult<()> {
    present_browser_url(pending.label(), pending.page(), no_open_browser)
}

#[doc = r" The failed result of an authorization the user denied or did not answer in time."]
fn unanswered(connection: &str, error: PluginAuthorizationError) -> CliResult<Output> {
    let (code, reason) = match &error {
        PluginAuthorizationError::Denied { reason, .. } => {
            ("authorization_denied", Some(reason.clone()))
        }
        PluginAuthorizationError::TimedOut => ("authorization_timed_out", None),
        PluginAuthorizationError::Connection(_)
        | PluginAuthorizationError::Plugin(_)
        | PluginAuthorizationError::Settings(_)
        | PluginAuthorizationError::CredentialMethod { .. }
        | PluginAuthorizationError::Failed(_)
        | PluginAuthorizationError::Cancelled
        | _ => return Err(error.into()),
    };
    let mut output = record_output(
        format!("Authorization failed: {error}"),
        json!({
            "schema": "clams.connection-authorize.v1",
            "connection_id": connection,
            "status": "failed",
            "error_code": code,
            "reason": reason,
        }),
    )?;
    output.exit_code = 1;
    output.failure = Some(error.into());
    output.outcome = CommandOutcome::Failed;
    Ok(output)
}

#[doc = r" Authorizes an already-registered plugin connection from a credential file or via browser."]
pub(super) fn run_immediate_authorization(
    engine: &mut clams_engine::Engine,
    id: ConnectionId,
    credential_file: Option<&std::path::Path>,
    no_open_browser: bool,
    timeout_seconds: u64,
) -> CliResult<()> {
    let mut plugins = InstalledPlugins::new(crate::args::plugins_dir());
    if let Some(path) = credential_file {
        let credential = super::config_file::read_bytes(
            path,
            "plugin credential file",
            MAX_PLUGIN_SECRET_BYTES,
        )?;
        engine.authorize_plugin_from_file(
            id,
            &mut plugins,
            &credential,
            crate::display::now_timestamp(),
        )?;
        return Ok(());
    }
    let pending = engine
        .begin_plugin_authorization(id, &mut plugins, crate::display::now_timestamp())
        .map_err(context(format!(
            "connection {id} was registered, but starting browser authorization failed; authorize later with `clams connection authorize {id}`"
        )))?;
    present(&pending, no_open_browser)?;
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(timeout_seconds))
        .ok_or("--timeout-seconds exceeds the representable deadline")?;
    let outcome = engine
        .finish_plugin_authorization(&pending, &mut plugins, deadline)
        .map_err(context(format!(
            "connection {id} was registered, but authorization did not complete; authorize later with `clams connection authorize {id}`"
        )))?;
    if let PreviousRevocation::Failed(reason) = outcome.previous_revocation
        && !presentation::json_mode()
    {
        presentation::write_stderr_text(&format!(
            "Saved the new authorization for {}, but could not revoke the previous credential ({reason}).",
            pending.label()
        ))?;
    }
    Ok(())
}

pub(super) fn authorize(args: &AuthorizeArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let id = super::selector::resolve_connection(&engine, &args.connection)?;
    let mut plugins = InstalledPlugins::new(crate::args::plugins_dir());
    if let Some(path) = &args.credential_file {
        let credential = super::config_file::read_bytes(
            path,
            "plugin credential file",
            MAX_PLUGIN_SECRET_BYTES,
        )?;
        engine.authorize_plugin_from_file(
            id,
            &mut plugins,
            &credential,
            crate::display::now_timestamp(),
        )?;
        return authorized(id, &args.connection);
    }
    let pending = engine
        .begin_plugin_authorization(id, &mut plugins, crate::display::now_timestamp())
        .map_err(context(format!(
            "could not start authorizing connection {id}"
        )))?;
    present(&pending, args.browser.no_open_browser)?;
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(args.browser.timeout_seconds()))
        .ok_or("--timeout-seconds exceeds the representable deadline")?;
    let outcome = match engine.finish_plugin_authorization(&pending, &mut plugins, deadline) {
        Ok(outcome) => outcome,
        Err(error) => return unanswered(&id.to_string(), error),
    };
    if let PreviousRevocation::Failed(reason) = outcome.previous_revocation
        && !presentation::json_mode()
    {
        presentation::write_stderr_text(&format!(
            "Saved the new authorization for {}, but could not revoke the previous credential ({reason}).",
            pending.label()
        ))?;
    }
    authorized(id, pending.label())
}

fn authorized(id: ConnectionId, label: &str) -> CliResult<Output> {
    let next = format!("clams connection sync {id}");
    record_output(
        format!("{label} is authorized; run `{next}`."),
        json!({
            "schema": "clams.connection-authorize.v1",
            "connection_id": id.to_string(),
            "status": "authorized",
            "next_command": next,
        }),
    )
}

pub(super) fn deauthorize(args: &DeauthorizeArgs) -> CliResult<Output> {
    let mut engine = crate::book::open()?;
    let id = super::selector::resolve_connection(&engine, &args.connection)?;
    presentation::confirm_removal(
        args.removal,
        &format!("revoking and clearing the saved credential of connection {id}"),
    )?;
    let saved = engine.plugin_credential_saved(id)?;
    let (status, message) = if args.removal.dry_run {
        let message = if saved {
            format!(
                "Dry run: connection {id} can be deauthorized; nothing was contacted or written."
            )
        } else {
            format!("Connection {id} is not authorized; nothing would change.")
        };
        (
            WriteStatus::DryRun {
                would_change: saved,
            },
            message,
        )
    } else {
        let mut plugins = InstalledPlugins::new(crate::args::plugins_dir());
        match engine.deauthorize_plugin_connection(id, &mut plugins) {
            Ok(Revocation::Revoked) => (
                WriteStatus::Applied,
                format!(
                    "Connection {id}: credential revoked and cleared; records are kept. Run connection authorize to sync it again."
                ),
            ),
            Ok(Revocation::ProviderManaged) => (
                WriteStatus::Applied,
                format!(
                    "Connection {id}: credential cleared locally; records are kept. Revoke the key at the provider."
                ),
            ),
            Ok(Revocation::NotAuthorized | _) => (
                WriteStatus::Unchanged,
                format!("Connection {id} is not authorized; nothing changed."),
            ),
            Err(error) => {
                return Err(context(format!(
                    "could not revoke the credential of connection {id}; it is still saved. Run connection deauthorize again to retry, or connection delete to remove the connection without revoking"
                ))(error));
            }
        }
    };
    record_output(
        message,
        status.with(json!({
            "schema": "clams.connection-deauthorize.v1",
            "connection_id": id.to_string(),
        })),
    )
}

#![doc = r" Plugin connection authorization: opens the plugin's page, waits for the answer and saves the issued credential; deauthorization revokes and clears it."]

use std::io::Read as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use clams_engine::connections::{
    MAX_ACCOUNT_KEY_BYTES, PendingAuthorization, PluginAuthorizationError, Revocation,
};
use clams_engine::plugins::{InstalledPlugins, installed_plugins};
use clams_engine::{LocalEngine, LocalEngineFactory};
use clams_journal::plugin::PluginId;
use serde_json::json;

use crate::args::connection::authorize::{AuthorizeArgs, DeauthorizeArgs};
use crate::storage::{CliResult, DiagnosticOutcome, Output, record_output};
use crate::write_status::WriteStatus;
use crate::{failure::context, presentation};

#[doc = r" Room for surrounding whitespace, such as a trailing newline, beyond the key's own bound."]
const WHITESPACE_BYTES: usize = 64;

#[doc = r" Where an installed plugin came from."]
enum Installed {
    #[doc = r" Not installed; authorizing reports that."]
    Missing,
    #[doc = r" From a local file."]
    File,
    #[doc = r" From this URL, signed by the Clams plugin registry's key or not."]
    Url(String, bool),
}

fn installed_source(plugin: &PluginId) -> CliResult<Installed> {
    let found = installed_plugins(&crate::args::plugins_dir())?
        .into_iter()
        .find(|installed| installed.manifest().id() == plugin);
    Ok(match found {
        None => Installed::Missing,
        Some(installed) => match installed.source() {
            None => Installed::File,
            Some(source) => {
                let key = crate::args::plugin::clams_registry_key()?;
                let signed = crate::plugin::in_clams_registry(Some(source))
                    && installed.publisher() == Some(&key);
                Installed::Url(source.to_string(), signed)
            }
        },
    })
}

#[doc = r" Reads the account key when `plugin` came from the Clams plugin registry, the only plugins that"]
#[doc = r" receive it; refuses a key offered to any other plugin and a missing key for a registry plugin."]
fn account_key(args: &AuthorizeArgs, plugin: &PluginId) -> CliResult<Option<Vec<u8>>> {
    let offered = args.key_file.is_some() || args.key_stdin;
    let registry = crate::args::plugin::clams_registry();
    let (source, trusted) = match installed_source(plugin)? {
        Installed::Missing => return Ok(None),
        Installed::File => ("a local file".to_owned(), false),
        Installed::Url(url, signed) => (url, signed),
    };
    match (trusted, offered) {
        (true, true) => read_key(args).map(Some),
        (true, false) => Err(format!(
            "plugin {plugin} from the Clams plugin registry needs your Clams account key; pass --key-file or --key-stdin"
        )
        .into()),
        (false, true) => Err(format!(
            "plugin {plugin} was installed from {source}, not signed by the Clams plugin registry {registry}, so it never receives your Clams account key; run connection authorize without --key-file or --key-stdin"
        )
        .into()),
        (false, false) => Ok(None),
    }
}

fn read_key(args: &AuthorizeArgs) -> CliResult<Vec<u8>> {
    let maximum = MAX_ACCOUNT_KEY_BYTES.saturating_add(WHITESPACE_BYTES);
    if let Some(path) = args.key_file.as_deref() {
        return super::config_file::read_bytes(path, "account key file", maximum);
    }
    let mut bytes = Vec::new();
    std::io::stdin()
        .lock()
        .take(u64::try_from(maximum)?.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > maximum {
        return Err(
            format!("the account key on stdin exceeds the {maximum}-byte input limit").into(),
        );
    }
    Ok(bytes)
}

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

#[doc = r" Prints the authorization page to stderr and, unless `no_open_browser`, opens it; a browser"]
#[doc = r" that cannot be opened is reported and the printed page still works."]
fn present(pending: &PendingAuthorization, no_open_browser: bool) -> CliResult<()> {
    let page = pending.page();
    presentation::write_stderr_text(&format!(
        "Approve {} in your browser at:\n  {page}\nWaiting for approval; press Ctrl-C to stop.",
        pending.label()
    ))?;
    if no_open_browser {
        return Ok(());
    }
    let opened = opener(page)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let failure = match opened {
        Ok(status) if status.success() => return Ok(()),
        Ok(status) => format!("the browser opener exited with {status}"),
        Err(error) => error.to_string(),
    };
    presentation::write_stderr_text(&format!(
        "Could not open a browser ({failure}); open the page above yourself."
    ))?;
    Ok(())
}

#[doc = r" The failed result of an authorization the user denied or did not answer in time."]
fn unanswered(connection: &str, error: PluginAuthorizationError) -> CliResult<Output> {
    let (code, reason) = match &error {
        PluginAuthorizationError::Denied { reason, .. } => {
            ("authorization_denied", Some(reason.clone()))
        }
        PluginAuthorizationError::TimedOut => ("authorization_timed_out", None),
        PluginAuthorizationError::Connection(..)
        | PluginAuthorizationError::InvalidAccountKey
        | PluginAuthorizationError::Plugin(..)
        | PluginAuthorizationError::Failed(..) => return Err(error.into()),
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
    output.diagnostic_outcome = DiagnosticOutcome::Failed;
    Ok(output)
}

pub(super) fn authorize(args: &AuthorizeArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
    let id = super::selector::resolve_connection(&engine, &args.connection)?;
    let plugin = engine.connection_plugin_id(id).map_err(context(format!(
        "could not start authorizing connection {id}"
    )))?;
    let key = account_key(args, &plugin)?;
    let mut plugins = InstalledPlugins::new(crate::args::plugins_dir());
    let pending = engine
        .begin_plugin_authorization(id, key.as_deref(), &mut plugins)
        .map_err(context(format!(
            "could not start authorizing connection {id}"
        )))?;
    drop(key);
    present(&pending, args.no_open_browser)?;
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(args.timeout_seconds))
        .ok_or("--timeout-seconds exceeds the representable deadline")?;
    if let Err(error) = engine.finish_plugin_authorization(&pending, &mut plugins, deadline) {
        return unanswered(&id.to_string(), error);
    }
    record_output(
        format!(
            "{} is authorized; run `clams-cli connection sync --connection {id}`.",
            pending.label()
        ),
        json!({
            "schema": "clams.connection-authorize.v1",
            "connection_id": id.to_string(),
            "status": "authorized",
        }),
    )
}

pub(super) fn deauthorize(args: &DeauthorizeArgs) -> CliResult<Output> {
    let mut engine = LocalEngine::open(&crate::args::data_root(), &LocalEngineFactory::default())?;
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
            Ok(Revocation::NotAuthorized) => (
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

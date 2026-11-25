#![doc = r" The CLI's redacted file log: one session per command, appending to `$HOME/.clams/logs`."]
#![doc = r""]
#![doc = r" Every command appends lines at `CLAMS_LOG` level (info when unset) to today's file, and"]
#![doc = r" `--verbose` also writes them to stderr outside `--json`. Private values are masked when"]
#![doc = r" each line is written, so the files can be shared as they are. Logging never changes a"]
#![doc = r" command's result: when the directory or key cannot be used the command still runs and a"]
#![doc = r" notice says why nothing was logged."]

mod fields;
mod files;
mod hint;
mod key;
mod layer;
mod level;
mod mask;
mod scrub;
mod typed;


use std::{
    io,
    path::Path,
    sync::{Arc, Mutex},
    time::{Instant, SystemTime},
};

use chrono::{DateTime, Utc};
use tracing_subscriber::prelude::*;

use crate::{args::Cli, storage::CommandOutcome};

pub(crate) use files::{directory, list};
pub(crate) use hint::{REPORT_HINT, after_error as hint_after_error};
pub(crate) use layer::error_chain;

#[doc = r" The text a command failure is logged with: its error chain, except that a plugin's"]
#[doc = r" free-form denial reason, which can name people or accounts, is logged as its code only."]
pub(crate) fn failure_text(error: &(dyn std::error::Error + 'static)) -> String {
    match error.downcast_ref::<clams_engine::connections::PluginAuthorizationError>() {
        Some(clams_engine::connections::PluginAuthorizationError::Denied { .. }) => {
            "authorization_denied".to_owned()
        }
        Some(_) | None => error_chain(error),
    }
}
pub(crate) use level::{LogLevel, UnsupportedLogLevel};

#[doc = r" A command's logging, from its start line to its finish line."]
pub(crate) struct Session {
    started: Instant,
    failure: Option<Arc<Mutex<Option<io::Error>>>>,
    notice: io::Result<()>,
    verbose: bool,
    json: bool,
}

#[doc = r" Writes a logging warning: never under `--json`, whose stderr carries only the error object;"]
#[doc = r" always under `--verbose`, which asked for the log on stderr; otherwise as an ordinary notice."]
fn warn(verbose: bool, json: bool, message: &str) -> io::Result<()> {
    if json {
        Ok(())
    } else if verbose {
        crate::presentation::write_stderr_text(message)
    } else {
        crate::presentation::notice(message)
    }
}

#[doc = r" Installs the log for this command and writes its start line."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`UnsupportedLogLevel`] for an unsupported `CLAMS_LOG`; the command must not run."]
pub(crate) fn start(cli: &Cli, matches: &clap::ArgMatches) -> Result<Session, UnsupportedLogLevel> {
    let level = level::from_setting(std::env::var_os("CLAMS_LOG").as_deref())?;
    let started = Instant::now();
    let typed = typed::TypedValues::from_matches(
        &<Cli as clap::CommandFactory>::command(),
        matches,
        &[&crate::args::data_root(), &crate::args::clams_home()],
    );
    let verbose = cli.log.verbose;
    let json = cli.output.json;
    let (failure, notice) = match install(level, verbose && !json, typed) {
        Ok(failure) => (Some(failure), Ok(())),
        Err(error) => (
            None,
            warn(
                verbose,
                json,
                &format!("warning: this command is not logged: {error}"),
            ),
        ),
    };
    let (command, flags) = invocation(matches);
    tracing::info!(
        target: "clams::command",
        command = command.as_str(),
        flags = flags.as_str(),
        version = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        root = %crate::args::data_root().display(),
        "command started"
    );
    Ok(Session {
        started,
        failure,
        notice,
        verbose,
        json,
    })
}

impl Session {
    #[doc = r" Writes the finish line and reports a log write failure as a notice."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the stderr error of a logging notice that could not be written."]
    pub(crate) fn finish(self, outcome: CommandOutcome) -> io::Result<()> {
        let elapsed_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::info!(
            target: "clams::command",
            outcome = outcome.as_str(),
            elapsed_ms,
            "command finished"
        );
        self.notice?;
        let Some(failure) = self.failure else {
            return Ok(());
        };
        let failure = match failure.lock() {
            Ok(mut failure) => failure.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        match failure {
            Some(error) => warn(
                self.verbose,
                self.json,
                &format!(
                    "warning: some log lines were not written to {}: {error}",
                    directory().display()
                ),
            ),
            None => Ok(()),
        }
    }
}

#[doc = r" Opens today's file and key, prunes old files and installs the global subscriber."]
fn install(
    level: LogLevel,
    mirror: bool,
    typed: typed::TypedValues,
) -> Result<Arc<Mutex<Option<io::Error>>>, String> {
    let directory = directory();
    let key_path = files::key_path();
    let key = key::load_or_create(&key_path)
        .map_err(|error| failure("could not use the log key", &key_path, &error))?;
    let today = DateTime::<Utc>::from(SystemTime::now()).date_naive();
    let file = files::DailyLog::open(directory.clone(), today)
        .map_err(|error| failure("could not open the log file in", &directory, &error))?;
    let run = clams_ledger::Uuid::new_v4().simple().to_string();
    let layer = layer::LogLayer::new(
        run.chars().take(RUN_ID_CHARS).collect(),
        level,
        mask::Masker::new(key, typed),
        Some(file),
        mirror,
    );
    let shared_failure = layer.failure();
    tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer))
        .map_err(|error| format!("could not install the logger: {error}"))?;
    match files::prune(&directory) {
        Ok(0) => {}
        Ok(deleted_count) => {
            tracing::debug!(target: "clams::logs", deleted_count, "deleted old log files");
        }
        Err(error) => {
            tracing::warn!(target: "clams::logs", error = %error, "could not delete old log files");
        }
    }
    Ok(shared_failure)
}

#[doc = r" Hex characters of the run id on each line; enough to tell this machine's runs apart."]
const RUN_ID_CHARS: usize = 12;

fn failure(action: &str, path: &Path, error: &io::Error) -> String {
    format!(
        "{action} {}: {error}; check that the directory is writable",
        path.display()
    )
}

#[doc = r" Whether a matched id names an argument rather than the group clap derives from a"]
#[doc = r" flattened struct, which it names after the struct in `UpperCamelCase`."]
fn is_argument(id: &str) -> bool {
    !id.bytes().any(|byte| byte.is_ascii_uppercase())
}

#[doc = r" The subcommand path and the names of the flags given on the command line, never their"]
#[doc = r" values."]
fn invocation(matches: &clap::ArgMatches) -> (String, String) {
    let mut command = Vec::new();
    let mut flags = Vec::new();
    let mut current = Some(matches);
    while let Some(level) = current {
        flags.extend(
            level
                .ids()
                .filter(|id| {
                    is_argument(id.as_str())
                        && matches!(
                            level.value_source(id.as_str()),
                            Some(clap::parser::ValueSource::CommandLine)
                        )
                })
                .map(|id| format!("--{}", id.as_str().replace('_', "-"))),
        );
        current = level.subcommand().map(|(name, child)| {
            command.push(name.to_owned());
            child
        });
    }
    flags.sort();
    flags.dedup();
    (command.join(" "), flags.join(","))
}

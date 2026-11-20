#![doc = r" CLI diagnostics capture selection, tracing start-up and session lifetime."]

mod fields;
mod layer;


use std::{error::Error, ffi::OsStr, fmt, path::PathBuf, process::ExitCode};

use clams_diagnostics::{
    CaptureConfig, CaptureKind, CollectionReason, Collector, Operation, Outcome, ProcessReason,
    Reason, RunId,
};
use layer::DiagnosticLayer;
use tracing_subscriber::prelude::*;

use crate::{ExecutionResult, storage::DiagnosticOutcome};

pub(super) struct Session {
    collector: Collector,
    recorder: clams_diagnostics::Recorder,
    open_spans: layer::OpenSpanCount,
    installed: bool,
}

#[doc = r" A `CLAMS_DEBUG` value other than `on` or `off`."]
#[derive(Debug)]
pub(super) struct UnsupportedDebugSetting(String);

impl fmt::Display for UnsupportedDebugSetting {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "CLAMS_DEBUG={} is not supported; set CLAMS_DEBUG to on or off, or unset it to use the build default",
            self.0
        )
    }
}

impl Error for UnsupportedDebugSetting {}

#[doc = r" Starts diagnostics capture when `CLAMS_DEBUG` or the build default selects it."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`UnsupportedDebugSetting`] for a `CLAMS_DEBUG` value other than `on` or `off`;"]
#[doc = r" nothing is captured and the command must not run."]
pub(super) fn start(
    matches: &clap::ArgMatches,
) -> Result<Option<Session>, UnsupportedDebugSetting> {
    Ok(debug_enabled(std::env::var_os("CLAMS_DEBUG").as_deref())?
        .then(|| capture(selected_data_roots(matches))))
}

#[doc = r" Debug builds capture unless `CLAMS_DEBUG=off`; release builds only with `CLAMS_DEBUG=on`."]
fn debug_enabled(setting: Option<&OsStr>) -> Result<bool, UnsupportedDebugSetting> {
    match setting {
        None => Ok(cfg!(debug_assertions)),
        Some(value) if value == OsStr::new("on") => Ok(true),
        Some(value) if value == OsStr::new("off") => Ok(false),
        Some(value) => Err(UnsupportedDebugSetting(
            value.to_string_lossy().into_owned(),
        )),
    }
}

fn capture(selected_data_roots: Vec<PathBuf>) -> Session {
    let diagnostics_root = std::env::var_os("CLAMS_DEBUG_ROOT")
        .map_or_else(clams_diagnostics::default_diagnostics_root, PathBuf::from);
    let collector = Collector::start(CaptureConfig::new(
        diagnostics_root,
        RunId::new_v4(),
        CaptureKind::Trace,
        selected_data_roots,
        clams_engine::Root::has_manifest,
    ));
    let recorder = collector.recorder();
    let layer = DiagnosticLayer::new(recorder.clone());
    let open_spans = layer.open_span_count();
    let installed =
        tracing::subscriber::set_global_default(tracing_subscriber::registry().with(layer)).is_ok();
    if !installed {
        recorder.mark_incomplete(Reason::Collection(CollectionReason::InvalidRecord));
    }
    Session {
        collector,
        recorder,
        open_spans,
        installed,
    }
}

fn selected_data_roots(matches: &clap::ArgMatches) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    collect_selected_roots(matches, &mut roots);
    if let Some((name, restore)) = matches.subcommand()
        && name == "restore"
        && let Ok(Some(destination)) = restore.try_get_one::<PathBuf>("destination")
    {
        push_unique(&mut roots, destination.clone());
    }
    if matches
        .subcommand()
        .is_some_and(|(name, _)| name == "restore")
    {
        push_unique(&mut roots, crate::args::data_root());
    }
    roots
}

fn collect_selected_roots(matches: &clap::ArgMatches, roots: &mut Vec<PathBuf>) {
    if let Some((name, subcommand)) = matches.subcommand() {
        if name == "config" || name == "help" {
            return;
        }
        collect_selected_roots(subcommand, roots);
        return;
    }
    if let Ok(root) = matches.try_get_one::<PathBuf>("root") {
        push_unique(roots, root.cloned().unwrap_or_else(crate::args::data_root));
    }
}

fn push_unique(roots: &mut Vec<PathBuf>, root: PathBuf) {
    if !roots.iter().any(|existing| existing == &root) {
        roots.push(root);
    }
}

impl Session {
    pub(super) fn dispatch(self, run: impl FnOnce() -> ExecutionResult) -> ExitCode {
        let result = if self.installed {
            let span = tracing::span!(
                target: "clams::diagnostics",
                tracing::Level::INFO,
                "cli_command",
                operation = Operation::CliCommand.as_str(),
                stage = "dispatch",
                outcome_class = tracing::field::Empty,
            );
            let entered = span.enter();
            let result = run();
            let outcome = match result.diagnostic_outcome {
                DiagnosticOutcome::Succeeded => Outcome::Succeeded,
                DiagnosticOutcome::Partial => Outcome::Partial,
                DiagnosticOutcome::Failed => Outcome::Failed,
                DiagnosticOutcome::Cancelled => Outcome::Cancelled,
            };
            span.record("outcome_class", outcome.as_str());
            drop(entered);
            drop(span);
            result
        } else {
            run()
        };
        self.finish();
        result.exit_code
    }

    fn finish(self) {
        if self.open_spans.get() != 0 {
            self.recorder
                .mark_incomplete(Reason::Process(ProcessReason::OpenSpanAtShutdown));
        }
        let _finish_outcome = self.collector.finish();
    }
}

#![doc = r" Presentation session: format, colour and terminal state."]

use std::{
    cell::RefCell,
    io::{self, IsTerminal as _},
    path::PathBuf,
};

use crate::args::Cli;

struct State {
    help_command: Option<String>,
    rerun_with_yes: Option<String>,
    explicit_root: Option<PathBuf>,
    allow_stale: bool,
    format: Format,
    tone: Tone,
    lines: usize,
    columns: Option<usize>,
    status_on_stderr: bool,
}

struct Format {
    plain: bool,
    json: bool,
    fields: Vec<String>,
}

struct Tone {
    quiet: bool,
    color: bool,
    verbose: bool,
}

thread_local! {
    static SESSION: RefCell<Option<State>> = const { RefCell::new(None) };
}

#[doc = r" Clears the process-wide CLI session when dropped."]
pub(crate) struct SessionGuard;

impl Drop for SessionGuard {
    fn drop(&mut self) {
        SESSION.with(|slot| {
            if let Ok(mut state) = slot.try_borrow_mut() {
                *state = None;
            }
        });
    }
}

#[doc = r" Signals that turn error color off."]
#[derive(Clone, Copy)]
pub(crate) struct ColorDisable {
    pub no_color_flag: bool,
    pub no_color_env: bool,
    pub term_dumb: bool,
}

#[doc = r" Signals that can turn error color on."]
#[derive(Clone, Copy)]
pub(crate) struct ColorEnable {
    pub force_color_env: bool,
    pub stderr_is_terminal: bool,
}

impl ColorDisable {
    pub(crate) fn from_process(no_color_flag: bool) -> Self {
        Self {
            no_color_flag,
            no_color_env: env_nonempty("NO_COLOR"),
            term_dumb: matches!(std::env::var("TERM"), Ok(value) if value == "dumb"),
        }
    }
}

impl ColorEnable {
    pub(crate) fn from_process() -> Self {
        Self {
            force_color_env: env_nonempty("FORCE_COLOR"),
            stderr_is_terminal: io::stderr().is_terminal(),
        }
    }
}

#[doc = r" Color is off for `--no-color`, a nonempty `NO_COLOR`, or `TERM=dumb`."]
#[doc = r" A nonempty `FORCE_COLOR` turns it on. Otherwise color follows stderr."]
pub(crate) fn color_from(disable: ColorDisable, enable: ColorEnable) -> bool {
    if disable.no_color_flag || disable.no_color_env || disable.term_dumb {
        false
    } else if enable.force_color_env {
        true
    } else {
        enable.stderr_is_terminal
    }
}

pub(crate) fn install(cli: &Cli, mut matches: &clap::ArgMatches) -> SessionGuard {
    let has_subcommand = matches.subcommand().is_some();
    let mut help_command = String::from("clams");
    while let Some((name, child)) = matches.subcommand() {
        help_command.push(' ');
        help_command.push_str(name);
        matches = child;
    }
    help_command.push_str(" --help");
    let disable = ColorDisable::from_process(cli.style.no_color);
    let enable = ColorEnable::from_process();
    let mut color = color_from(disable, enable);
    if color {
        let vt_ready = super::terminal::enable_ansi_colors();
        if !vt_ready && !enable.force_color_env {
            color = false;
        }
    }
    let state = State {
        help_command: has_subcommand.then_some(help_command),
        rerun_with_yes: build_rerun_with_yes(),
        explicit_root: cli.root.clone(),
        allow_stale: false,
        format: Format {
            plain: cli.output.plain,
            json: cli.output.json,
            fields: cli
                .output
                .json_fields
                .iter()
                .map(|field| field.trim().to_owned())
                .filter(|field| !field.is_empty())
                .collect(),
        },
        tone: Tone {
            quiet: cli.output.quiet,
            color,
            verbose: cli.log.verbose || env_nonempty("CLAMS_DEBUG"),
        },
        lines: positive_env("LINES").unwrap_or(24),
        columns: positive_env("COLUMNS").or_else(super::terminal::stdout_columns),
        status_on_stderr: false,
    };
    SESSION.with(|slot| *slot.borrow_mut() = Some(state));
    SessionGuard
}

pub(crate) fn explicit_root() -> Option<PathBuf> {
    SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|state| state.explicit_root.clone())
    })
}

pub(super) fn help_command() -> Option<String> {
    SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|state| state.help_command.clone())
    })
}

pub(super) fn rerun_with_yes() -> Option<String> {
    SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|state| state.rerun_with_yes.clone())
    })
}

pub(crate) fn allow_stale() -> bool {
    flag(|state| state.allow_stale)
}

pub(crate) fn set_allow_stale(allow: bool) {
    SESSION.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.allow_stale = allow;
        }
    });
}

fn build_rerun_with_yes() -> Option<String> {
    let mut parts = vec!["clams".to_owned()];
    let mut has_yes = false;
    for raw in std::env::args_os().skip(1) {
        let arg = raw.to_string_lossy();
        if arg == "--yes" || arg == "-y" {
            has_yes = true;
        }
        if arg.contains(char::is_whitespace) || arg.contains('\'') {
            parts.push(format!("'{}'", arg.replace('\'', "'\\''")));
        } else {
            parts.push(arg.into_owned());
        }
    }
    if parts.len() <= 1 {
        return None;
    }
    if !has_yes {
        parts.push("--yes".to_owned());
    }
    Some(parts.join(" "))
}

pub(crate) fn plain() -> bool {
    flag(|state| state.format.plain)
}

pub(crate) fn quiet() -> bool {
    flag(|state| state.tone.quiet)
}

pub(crate) fn json_mode() -> bool {
    flag(|state| state.format.json)
}

pub(crate) fn json_fields() -> Vec<String> {
    SESSION.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or_else(Vec::new, |state| state.format.fields.clone())
    })
}

pub(crate) fn color_enabled() -> bool {
    flag(|state| state.tone.color)
}

pub(crate) fn verbose() -> bool {
    flag(|state| state.tone.verbose)
}

pub(crate) fn line_limit() -> usize {
    SESSION.with(|slot| slot.borrow().as_ref().map_or(24, |state| state.lines))
}

pub(crate) fn columns() -> Option<usize> {
    SESSION.with(|slot| slot.borrow().as_ref().and_then(|state| state.columns))
}

pub(crate) fn status_on_stderr() -> bool {
    flag(|state| state.status_on_stderr)
}

pub(crate) fn mark_status_on_stderr() {
    SESSION.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.status_on_stderr = true;
        }
    });
}

fn flag(read: impl FnOnce(&State) -> bool) -> bool {
    SESSION.with(|slot| slot.borrow().as_ref().is_some_and(read))
}

fn env_nonempty(name: &str) -> bool {
    matches!(std::env::var(name), Ok(value) if !value.is_empty())
}

fn positive_env(name: &str) -> Option<usize> {
    let Ok(raw) = std::env::var(name) else {
        return None;
    };
    let Ok(value) = raw.parse::<usize>() else {
        return None;
    };
    if value == 0 { None } else { Some(value) }
}

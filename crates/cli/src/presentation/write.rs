#![doc = r" Writers for stdout, stderr and exit codes."]

use std::{
    error::Error,
    io::{self, IsTerminal as _, Write as _},
    process::{Command, ExitCode, Stdio},
};

use serde::Serialize;

use super::session::{color_enabled, json_mode, line_limit, quiet};
use crate::helptext;

const EXIT_USAGE: u8 = 2;
const EXIT_DIAGNOSTIC_LOST: u8 = 74;

pub(crate) fn concise_help_exit() -> ExitCode {
    match writeln!(io::stdout(), "{}", helptext::CONCISE) {
        Ok(()) => ExitCode::from(EXIT_USAGE),
        Err(error) => {
            let notice = writeln!(io::stderr(), "error: could not write help: {error}");
            if notice.is_err() {
                ExitCode::from(EXIT_DIAGNOSTIC_LOST)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

pub(crate) fn notice(message: &str) -> io::Result<()> {
    if quiet() || (!super::session::verbose() && !io::stderr().is_terminal()) {
        return Ok(());
    }
    writeln!(io::stderr(), "{message}")
}

#[doc = "Encodes one JSON value compactly, the only JSON layout the CLI emits."]
#[doc = "# Errors"]
#[doc = "Returns the serialization error of a value that cannot be encoded as JSON."]
pub(crate) fn format_json(value: &impl Serialize) -> Result<String, serde_json::Error> {
    serde_json::to_string(value)
}

pub(crate) fn write_stdout_text(text: &str) -> io::Result<()> {
    if should_page(text) && page(text).is_ok() {
        return Ok(());
    }
    let mut stdout = io::stdout().lock();
    stdout.write_all(text.as_bytes())?;
    if !text.ends_with('\n') {
        writeln!(stdout)?;
    }
    stdout.flush()
}

pub(crate) fn write_stderr_text(text: &str) -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    writeln!(stderr, "{text}")?;
    stderr.flush()
}

pub(crate) fn write_error(error: &dyn Error) -> io::Result<()> {
    if json_mode() {
        return write_json_error(error);
    }
    let mut stderr = io::stderr().lock();
    let diagnostic = error_text(error);
    if color_enabled() {
        writeln!(
            stderr,
            "{}",
            diagnostic.replacen("error:", "\u{1b}[31merror:\u{1b}[0m", 1)
        )?;
    } else {
        writeln!(stderr, "{diagnostic}")?;
    }
    stderr.flush()
}

#[doc = "Writes one `error`/`caused_by` JSON object to stderr without requiring a parsed session."]
#[doc = "# Errors"]
#[doc = "Returns the stderr write or flush error."]
pub(crate) fn write_json_error(error: &dyn Error) -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    writeln!(stderr, "{}", error_json(error))?;
    stderr.flush()
}

pub(super) fn error_text(error: &dyn Error) -> String {
    let mut diagnostic = format!("error: {error}");
    let mut cause = error.source();
    for _ in 0..16 {
        let Some(current) = cause else {
            break;
        };
        diagnostic.push_str("\n  caused by: ");
        diagnostic.push_str(&current.to_string());
        cause = current.source();
    }
    diagnostic
}

fn should_page(text: &str) -> bool {
    !json_mode() && !quiet() && io::stdout().is_terminal() && text.lines().count() > line_limit()
}

fn page(text: &str) -> io::Result<()> {
    let mut child = pager().stdin(Stdio::piped()).spawn()?;
    let Some(mut stdin) = child.stdin.take() else {
        return Err(io::Error::other("pager accepted no input"));
    };
    writeln!(stdin, "{text}")?;
    drop(stdin);
    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("pager exited unsuccessfully"))
    }
}

fn pager() -> Command {
    if let Some(command) = pager_from_env() {
        return command;
    }
    let mut command = Command::new("less");
    command.args(["-FIRX"]);
    command
}

fn pager_from_env() -> Option<Command> {
    let Ok(value) = std::env::var("PAGER") else {
        return None;
    };
    let mut parts = value.split_whitespace();
    let program = parts.next()?;
    if program.is_empty() {
        return None;
    }
    let mut command = Command::new(program);
    command.args(parts);
    Some(command)
}

fn error_json(error: &dyn Error) -> String {
    let mut caused_by = Vec::new();
    let mut fault = None;
    let mut cause = error.source();
    for _ in 0..16 {
        let Some(current) = cause else {
            break;
        };
        fault = fault.or_else(|| current.downcast_ref::<crate::config::InputFault>());
        caused_by.push(current.to_string());
        cause = current.source();
    }
    let mut body = serde_json::json!({
        "error": error.to_string(),
        "caused_by": caused_by,
    });
    if let (Some(fault), Some(body)) = (fault, body.as_object_mut()) {
        body.insert("hint".into(), fault.hint.clone().into());
        if !fault.field.is_empty() {
            body.insert("field".into(), fault.field.clone().into());
        }
    }
    match serde_json::to_string(&body) {
        Ok(encoded) => encoded,
        Err(error) => {
            let detail = error.to_string().replace(['"', '\\', '\n', '\r'], " ");
            format!("{{\"error\":\"could not encode the error: {detail}\",\"caused_by\":[]}}")
        }
    }
}

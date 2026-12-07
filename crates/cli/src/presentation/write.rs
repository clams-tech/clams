#![doc = r" Writers for stdout, stderr and exit codes."]

use std::{
    error::Error,
    io::{self, IsTerminal as _, Write},
    process::{Command, ExitCode, Stdio},
};

use clap::CommandFactory as _;
use serde::Serialize;

use super::session::{color_enabled, json_mode, line_limit, quiet};

const EXIT_DIAGNOSTIC_LOST: u8 = 74;

pub(crate) fn concise_help_exit() -> ExitCode {
    let help = crate::args::Cli::command().render_help();
    match write!(io::stdout(), "{help}") {
        Ok(()) => ExitCode::SUCCESS,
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
    if json_mode() || quiet() || (!super::session::verbose() && !io::stderr().is_terminal()) {
        return Ok(());
    }
    writeln!(io::stderr(), "{message}")
}

#[doc = "Encodes one JSON value compactly, applying global `--fields` projection when requested."]
#[doc = "# Errors"]
#[doc = "Returns the serialization error of a value that cannot be encoded as JSON."]
pub(crate) fn format_json(value: &impl Serialize) -> Result<String, serde_json::Error> {
    let fields = super::session::json_fields();
    if fields.is_empty() {
        return serde_json::to_string(value);
    }
    let projected = super::fields::project_json_fields(serde_json::to_value(value)?, &fields);
    serde_json::to_string(&projected)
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

pub(crate) fn write_error(error: &(dyn Error + 'static)) -> io::Result<()> {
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

#[doc = "Writes one structured `clams.error.v1` JSON diagnostic for a clap parse error with field, help and `next_command`."]
#[doc = "# Errors"]
#[doc = "Returns the stderr write or flush error."]
pub(crate) fn write_clap_json_error(
    error: &clap::Error,
    arguments: &[std::ffi::OsString],
) -> io::Result<()> {
    let field = clap_error_field(error);
    let help = clap_help_command(arguments);
    let diagnostic = Diagnostic {
        schema: "clams.error.v1",
        code: "invalid_arguments",
        error: error.to_string(),
        caused_by: Vec::new(),
        next_command: Some(help.clone()),
        help: Some(help),
        field,
    };
    let line = match serde_json::to_string(&diagnostic) {
        Ok(encoded) => encoded,
        Err(err) => {
            let detail = err.to_string().replace(['"', '\\', '\n', '\r'], " ");
            format!(
                "{{\"schema\":\"clams.error.v1\",\"code\":\"invalid_arguments\",\"error\":\"{detail}\",\"caused_by\":[]}}"
            )
        }
    };
    let mut stderr = io::stderr().lock();
    writeln!(stderr, "{line}")?;
    stderr.flush()
}

fn clap_error_field(error: &clap::Error) -> Option<String> {
    use clap::error::ContextKind;
    for kind in [
        ContextKind::InvalidArg,
        ContextKind::InvalidSubcommand,
        ContextKind::InvalidValue,
    ] {
        if let Some(value) = error.get(kind) {
            let text = value.to_string();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn clap_help_command(arguments: &[std::ffi::OsString]) -> String {
    let mut path = vec!["clams".to_owned()];
    let mut cmd = <crate::args::Cli as clap::CommandFactory>::command();
    let mut skip_next = false;
    for arg in arguments.iter().skip(1) {
        let Some(text) = arg.to_str() else {
            continue;
        };
        if text == "--" {
            break;
        }
        if skip_next {
            skip_next = false;
            continue;
        }
        if text == "--root" {
            skip_next = true;
            continue;
        }
        if text.starts_with('-') {
            continue;
        }
        if let Some(sub) = cmd.find_subcommand(text).cloned() {
            path.push(text.to_owned());
            cmd = sub;
        } else {
            break;
        }
    }
    path.push("--help".to_owned());
    path.join(" ")
}

#[doc = "Writes one `error`/`caused_by` JSON object to stderr without requiring a parsed session."]
#[doc = "# Errors"]
#[doc = "Returns the stderr write or flush error."]
pub(crate) fn write_json_error(error: &(dyn Error + 'static)) -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    writeln!(stderr, "{}", error_json(error))?;
    stderr.flush()
}

pub(super) fn error_text(error: &(dyn Error + 'static)) -> String {
    let failure = diagnostic(error);
    let mut text = format!("error: {}", failure.error);
    for reason in failure.caused_by {
        text.push_str("\n  caused by: ");
        text.push_str(&reason);
    }
    if let Some(command) = failure.next_command
        && !text.contains(&command)
    {
        text.push_str("\nNext: ");
        text.push_str(&command);
    }
    if let Some(help) = failure.help
        && !text.contains(&help)
    {
        text.push_str("\nHelp: ");
        text.push_str(&help);
    }
    text
}

#[doc = r" Streams a result to stdout as `write` produces it, through the pager when a person reads"]
#[doc = r" human output on a terminal, so output of any length never has to be held in memory. A"]
#[doc = r" reader who quits the pager early ends the output without an error; a pager that exits"]
#[doc = r" unsuccessfully is an error."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the error of `write`, of writing stdout, or of waiting for the pager."]
pub(crate) fn stream_stdout(
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    if !json_mode()
        && !quiet()
        && io::stdout().is_terminal()
        && let Some(mut command) = pager()
        && let Ok(mut child) = command.stdin(Stdio::piped()).spawn()
        && let Some(stdin) = child.stdin.take()
    {
        let mut stdin = io::BufWriter::new(stdin);
        let written = write(&mut stdin).and_then(|()| stdin.flush());
        drop(stdin);
        if !child.wait()?.success() {
            return Err(io::Error::other("pager exited unsuccessfully"));
        }
        return match written {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            written => written,
        };
    }
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    write(&mut stdout)?;
    stdout.flush()
}

fn should_page(text: &str) -> bool {
    !json_mode() && !quiet() && io::stdout().is_terminal() && text.lines().count() > line_limit()
}

fn page(text: &str) -> io::Result<()> {
    let Some(mut command) = pager() else {
        return Err(io::Error::other("pager disabled"));
    };
    let mut child = command.stdin(Stdio::piped()).spawn()?;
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

fn pager() -> Option<Command> {
    if let Ok(value) = std::env::var("PAGER") {
        let mut parts = split_command_words(&value).into_iter();
        let program = parts.next()?;
        let mut command = Command::new(program);
        command.args(parts);
        return Some(command);
    }
    let mut command = Command::new("less");
    command.args(["-FIRX"]);
    Some(command)
}

fn split_command_words(value: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for character in value.chars() {
        if let Some(open) = quote {
            if character == open {
                quote = None;
            } else {
                current.push(character);
            }
        } else if character == '"' || character == '\'' {
            quote = Some(character);
        } else if character.is_whitespace() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        } else {
            current.push(character);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

#[derive(Serialize)]
struct Diagnostic {
    schema: &'static str,
    code: &'static str,
    error: String,
    caused_by: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    help: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field: Option<String>,
}

fn diagnostic(error: &(dyn Error + 'static)) -> Diagnostic {
    let headline = error.to_string();
    let mut caused_by = Vec::new();
    let mut code: Option<&'static str> = None;
    let mut next_command: Option<String> = None;
    let mut field = None;
    if let Some(found) = crate::failure::classify(error) {
        code = Some(found.code);
        if let Some(command) = found.next_command {
            next_command = Some(command.to_owned());
        }
    }
    let mut cause = error.source();
    for _ in 0..16 {
        let Some(current) = cause else {
            break;
        };
        classify_cause(current, &mut code, &mut next_command, &mut field);
        let detail = current.to_string();
        if !current.is::<clams_engine::JournalGenerationError>() || detail != headline {
            caused_by.push(detail);
        }
        cause = current.source();
    }
    let final_code = if let Some(matched) = code {
        matched
    } else {
        let fallback = crate::failure::classify_headline(&headline);
        if next_command.is_none()
            && let Some(command) = fallback.next_command
        {
            next_command = Some(command.to_owned());
        }
        fallback.code
    };
    if final_code == "confirmation_required" && next_command.is_none() {
        next_command = super::session::rerun_with_yes();
    }
    Diagnostic {
        schema: "clams.error.v1",
        code: final_code,
        error: headline,
        caused_by,
        next_command,
        help: super::session::help_command(),
        field,
    }
}

fn classify_cause(
    current: &(dyn Error + 'static),
    code: &mut Option<&'static str>,
    next_command: &mut Option<String>,
    field: &mut Option<String>,
) {
    if let Some(fault) = current.downcast_ref::<crate::config::InputFault>() {
        *code = Some("invalid_input");
        *next_command = Some(fault.hint.clone());
        *field = (!fault.field.is_empty()).then(|| fault.field.clone());
    } else if ((*code).is_none() || *code == Some("error"))
        && let Some(found) = crate::failure::classify(current)
    {
        *code = Some(found.code);
        if next_command.is_none()
            && let Some(command) = found.next_command
        {
            *next_command = Some(command.to_owned());
        }
    }
}

fn error_json(error: &(dyn Error + 'static)) -> String {
    match serde_json::to_string(&diagnostic(error)) {
        Ok(encoded) => encoded,
        Err(error) => {
            let detail = error.to_string().replace(['"', '\\', '\n', '\r'], " ");
            format!(
                "{{\"schema\":\"clams.error.v1\",\"code\":\"output_error\",\"error\":\"could not encode the error: {detail}\",\"caused_by\":[]}}"
            )
        }
    }
}

#![doc = "Parsing and validation of the process command-line arguments."]

use std::ffi::{OsStr, OsString};

use clap::{ArgMatches, Command, CommandFactory as _, FromArgMatches as _};

use super::Cli;

#[doc = "Parses one invocation, keeping help/version human and --json argument errors structured."]
pub(crate) fn parse() -> (Cli, Command, ArgMatches) {
    let arguments: Vec<OsString> = std::env::args_os().collect();
    let mut command = Cli::command();
    let matches = command
        .try_get_matches_from_mut(&arguments)
        .unwrap_or_else(|error| exit(&error, &arguments));
    let cli = Cli::from_arg_matches(&matches)
        .and_then(Cli::validate)
        .unwrap_or_else(|error| exit(&error, &arguments));
    (cli, command, matches)
}

fn wants_json_error(arguments: &[OsString]) -> bool {
    let mut skip_next = false;
    let mut first_subcommand = None;
    for argument in arguments
        .iter()
        .skip(1)
        .take_while(|argument| argument.as_os_str() != OsStr::new("--"))
    {
        if argument == "--json" {
            return true;
        }
        if skip_next {
            skip_next = false;
            continue;
        }
        if argument == "--root" {
            skip_next = true;
            continue;
        }
        if argument.to_string_lossy().starts_with('-') {
            continue;
        }
        if first_subcommand.is_none() {
            first_subcommand = Some(argument.as_os_str());
        }
    }
    first_subcommand == Some(OsStr::new("spec"))
}

fn exit(error: &clap::Error, arguments: &[OsString]) -> ! {
    if !wants_json_error(arguments) || !error.use_stderr() {
        error.exit();
    }
    let code = if crate::presentation::write_clap_json_error(error, arguments).is_err() {
        i32::from(crate::EXIT_DIAGNOSTIC_LOST)
    } else {
        error.exit_code()
    };
    std::process::exit(code)
}

#![doc = "Parsing and validation of the process command-line arguments."]

use std::ffi::{OsStr, OsString};

use clap::{ArgMatches, CommandFactory as _, FromArgMatches as _};

use super::Cli;

#[doc = "Parses one invocation, keeping help/version human and --json argument errors structured."]
pub(crate) fn parse() -> (Cli, ArgMatches) {
    let arguments: Vec<OsString> = std::env::args_os().collect();
    let matches = Cli::command()
        .try_get_matches_from(&arguments)
        .unwrap_or_else(|error| exit(&error, &arguments));
    let cli = Cli::from_arg_matches(&matches)
        .and_then(Cli::validate)
        .unwrap_or_else(|error| exit(&error, &arguments));
    (cli, matches)
}

fn exit(error: &clap::Error, arguments: &[OsString]) -> ! {
    let json = arguments
        .iter()
        .skip(1)
        .take_while(|argument| argument.as_os_str() != OsStr::new("--"))
        .any(|argument| argument == "--json");
    if !json || !error.use_stderr() {
        error.exit();
    }
    let code = if crate::presentation::write_json_error(error).is_err() {
        i32::from(crate::EXIT_DIAGNOSTIC_LOST)
    } else {
        error.exit_code()
    };
    std::process::exit(code)
}

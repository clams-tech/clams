#![doc = "Presents the current Clap command definitions as the public command spec."]

use crate::{
    args::Cli,
    storage::{CliResult, Output, output},
};
use clap::{Arg, ArgAction, Command, CommandFactory as _};
use serde_json::{Value, json};

pub(crate) fn run() -> CliResult<Output> {
    let mut root = Cli::command();
    root.build();
    let mut spec = command(&root);
    if let Some(object) = spec.as_object_mut() {
        object.insert("schema".to_owned(), json!("clams.spec.v1"));
    }
    output("", spec)
}

fn command(command: &Command) -> Value {
    json!({
        "name": command.get_name(),
        "about": command.get_about().map(ToString::to_string),
        "args": command.get_arguments().filter(|arg| !arg.is_hide_set() && !matches!(arg.get_action(), ArgAction::Help | ArgAction::HelpShort | ArgAction::HelpLong | ArgAction::Version)).map(argument).collect::<Vec<_>>(),
        "subcommands": command.get_subcommands().filter(|child| !child.is_hide_set() && child.get_name() != "help").map(self::command).collect::<Vec<_>>(),
    })
}

fn argument(argument: &Arg) -> Value {
    let choices = argument
        .get_possible_values()
        .into_iter()
        .filter(|value| !value.is_hide_set())
        .map(|value| value.get_name().to_owned())
        .collect::<Vec<_>>();
    json!({
        "name": argument.get_id().as_str(),
        "about": argument.get_help().map(ToString::to_string),
        "required": argument.is_required_set(),
        "possible_values": choices,
    })
}

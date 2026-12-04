#![doc = "Presents the current Clap command definitions as the public command spec."]

use crate::{
    args::Cli,
    storage::{CliResult, Output, output},
};
use clap::{Arg, ArgAction, ArgGroup, Command, CommandFactory as _};
use serde_json::{Value, json};

pub(crate) fn run(path: &[String], depth: Option<usize>) -> CliResult<Output> {
    let mut root = Cli::command();
    root.build();
    let mut selected = &root;
    for name in path {
        selected = selected.find_subcommand(name)
            .filter(|child| !child.is_hide_set() && child.get_name() != "help")
            .ok_or_else(|| format!("unexpected argument '{name}' in command path; run {} --help for available commands", selected.get_bin_name().unwrap_or("clams")))?;
    }
    let include_globals = path.is_empty();
    let mut spec = command(selected, include_globals, depth);
    if let Some(object) = spec.as_object_mut() {
        if !path.is_empty() {
            object.insert("global_args".into(), json!(global_flag_names(&root)));
            object.insert(
                "help".into(),
                json!(selected.clone().render_long_help().to_string()),
            );
        }
        object.insert("schema".to_owned(), json!("clams.spec.v1"));
    }
    output("", spec)
}

fn global_flag_names(root: &Command) -> Vec<String> {
    root.get_arguments()
        .filter(|arg| arg.is_global_set() && !arg.is_hide_set())
        .filter_map(|arg| {
            arg.get_long()
                .map(|name| format!("--{name}"))
                .or_else(|| arg.get_short().map(|name| format!("-{name}")))
        })
        .collect()
}

fn command(command: &Command, include_globals: bool, depth: Option<usize>) -> Value {
    let args = command.get_arguments().filter(|arg| {
        !arg.is_hide_set()
            && (include_globals || !arg.is_global_set())
            && !matches!(
                arg.get_action(),
                ArgAction::Help | ArgAction::HelpShort | ArgAction::HelpLong | ArgAction::Version
            )
    });
    let groups = command.get_groups().filter_map(group);
    let subcommands = match depth {
        Some(0) => Vec::new(),
        remaining => {
            let next_depth = remaining.map(|value| value.saturating_sub(1));
            command
                .get_subcommands()
                .filter(|child| !child.is_hide_set() && child.get_name() != "help")
                .map(|child| self::command(child, false, next_depth))
                .collect()
        }
    };
    let path: Vec<_> = command
        .get_bin_name()
        .unwrap_or(command.get_name())
        .split_whitespace()
        .skip(1)
        .collect();
    json!({
        "name": command.get_name(),
        "about": command.get_about().map(ToString::to_string),
        "usage": command.clone().render_usage().to_string(),
        "config_reference": crate::config::reference_command(&path),
        "args": args.map(|arg| argument(command, arg)).collect::<Vec<_>>(),
        "groups": groups.collect::<Vec<_>>(),
        "subcommands": subcommands,
    })
}

fn group(group: &ArgGroup) -> Option<Value> {
    let multiple = group.clone().is_multiple();
    let required = group.is_required_set();
    (required || !multiple).then(|| {
        json!({
            "name": group.get_id().as_str(),
            "members": group.get_args().map(clap::Id::as_str).collect::<Vec<_>>(),
            "required": required,
            "multiple": multiple,
        })
    })
}

fn argument(command: &Command, argument: &Arg) -> Value {
    let values = argument.get_possible_values();
    let visible = values.iter().filter(|value| !value.is_hide_set());
    let descriptions = visible
        .clone()
        .filter_map(|value| {
            value
                .get_help()
                .map(|help| (value.get_name(), help.to_string()))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let choices = visible
        .map(clap::builder::PossibleValue::get_name)
        .collect::<Vec<_>>();
    let defaults = argument
        .get_default_values()
        .iter()
        .map(|value| value.to_string_lossy())
        .collect::<Vec<_>>();
    let conflicts = command
        .get_arg_conflicts_with(argument)
        .into_iter()
        .map(|arg| arg.get_id().as_str())
        .collect::<Vec<_>>();
    let range = argument.get_num_args().unwrap_or_default();
    let about = argument
        .get_long_help()
        .or_else(|| argument.get_help())
        .map(ToString::to_string);
    json!({
        "name": argument.get_id().as_str(),
        "long": argument.get_long().map(|name| format!("--{name}")),
        "short": argument.get_short().map(|name| format!("-{name}")),
        "position": argument.get_index(),
        "global": argument.is_global_set(),
        "about": about,
        "required": argument.is_required_set(),
        "value_names": argument.get_value_names().unwrap_or_default().iter().map(clap::builder::Str::as_str).collect::<Vec<_>>(),
        "min_values": range.min_values(),
        "max_values": (range.max_values() != usize::MAX).then_some(range.max_values()),
        "repeatable": matches!(argument.get_action(), ArgAction::Append | ArgAction::Count),
        "value_delimiter": argument.get_value_delimiter().map(|delimiter| delimiter.to_string()),
        "defaults": defaults,
        "possible_values": choices,
        "value_descriptions": descriptions,
        "conflicts": conflicts,
    })
}

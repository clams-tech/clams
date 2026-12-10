#![doc = "Presents the current Clap command definitions as the public command spec."]

mod safety;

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
    let mut spec = command(selected, include_globals, depth)?;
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

fn visible_subcommands(command: &Command) -> impl Iterator<Item = &Command> {
    command
        .get_subcommands()
        .filter(|child| !child.is_hide_set() && child.get_name() != "help")
}

fn is_visible_arg(arg: &Arg, include_globals: bool) -> bool {
    !arg.is_hide_set()
        && (include_globals || !arg.is_global_set())
        && !matches!(
            arg.get_action(),
            ArgAction::Help | ArgAction::HelpShort | ArgAction::HelpLong | ArgAction::Version
        )
}

fn has_visible_long_flag(command: &Command, long: &str) -> bool {
    command
        .get_arguments()
        .any(|arg| !arg.is_hide_set() && arg.get_long() == Some(long))
}

fn insert_leaf_safety(
    map: &mut serde_json::Map<String, Value>,
    command: &Command,
    path: &[&str],
) -> CliResult<()> {
    let metadata = safety::for_path(path).ok_or_else(|| {
        format!(
            "leaf command '{}' is missing safety metadata",
            path.join(" ")
        )
    })?;
    map.insert("effect".to_owned(), json!(metadata.effect.as_str()));
    map.insert("book".to_owned(), json!(metadata.book.as_str()));
    map.insert("network".to_owned(), json!(metadata.network.as_str()));
    insert_true(
        map,
        "supports_dry_run",
        has_visible_long_flag(command, "dry-run"),
    );
    insert_true(map, "supports_yes", has_visible_long_flag(command, "yes"));
    Ok(())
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

fn command(command: &Command, include_globals: bool, depth: Option<usize>) -> CliResult<Value> {
    let path: Vec<_> = command
        .get_bin_name()
        .unwrap_or(command.get_name())
        .split_whitespace()
        .skip(1)
        .collect();
    let args: Vec<Value> = command
        .get_arguments()
        .filter(|arg| is_visible_arg(arg, include_globals))
        .map(|arg| argument(command, &path, arg))
        .collect();
    let groups: Vec<Value> = command.get_groups().filter_map(group).collect();
    let is_leaf = visible_subcommands(command).next().is_none();
    let subcommands: Vec<Value> = match depth {
        Some(0) => Vec::new(),
        remaining => {
            let next_depth = remaining.map(|value| value.saturating_sub(1));
            visible_subcommands(command)
                .map(|child| self::command(child, false, next_depth))
                .collect::<CliResult<Vec<_>>>()?
        }
    };
    let mut map = serde_json::Map::new();
    map.insert("name".to_owned(), json!(command.get_name()));
    insert_opt(
        &mut map,
        "about",
        command.get_about().map(ToString::to_string),
    );
    map.insert(
        "usage".to_owned(),
        json!(command.clone().render_usage().to_string()),
    );
    insert_opt(
        &mut map,
        "config_reference",
        crate::config::reference_command(&path),
    );
    if is_leaf {
        insert_leaf_safety(&mut map, command, &path)?;
    }
    insert_vec(&mut map, "args", &args);
    insert_vec(&mut map, "groups", &groups);
    insert_vec(&mut map, "subcommands", &subcommands);
    Ok(Value::Object(map))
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

fn argument(command: &Command, path: &[&str], argument: &Arg) -> Value {
    let values = argument.get_possible_values();
    let visible = values.iter().filter(|value| !value.is_hide_set());
    let descriptions = visible
        .clone()
        .filter_map(|value| {
            value
                .get_help()
                .map(|help| (value.get_name().to_owned(), help.to_string()))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let choices: Vec<&str> = visible
        .map(clap::builder::PossibleValue::get_name)
        .collect();
    let defaults: Vec<String> = argument
        .get_default_values()
        .iter()
        .map(|value| value.to_string_lossy().into_owned())
        .collect();
    let conflicts: Vec<&str> = command
        .get_arg_conflicts_with(argument)
        .into_iter()
        .map(|arg| arg.get_id().as_str())
        .collect();
    let value_names: Vec<&str> = argument
        .get_value_names()
        .unwrap_or_default()
        .iter()
        .map(clap::builder::Str::as_str)
        .collect();
    let range = argument.get_num_args().unwrap_or_default();
    let about = argument
        .get_long_help()
        .or_else(|| argument.get_help())
        .map(ToString::to_string);
    let mut map = serde_json::Map::new();
    map.insert("name".to_owned(), json!(argument.get_id().as_str()));
    insert_opt(
        &mut map,
        "long",
        argument.get_long().map(|name| format!("--{name}")),
    );
    insert_opt(
        &mut map,
        "short",
        argument.get_short().map(|name| format!("-{name}")),
    );
    insert_opt(&mut map, "position", argument.get_index());
    insert_true(&mut map, "global", argument.is_global_set());
    insert_opt(&mut map, "about", about);
    insert_true(&mut map, "required", argument.is_required_set());
    insert_true(
        &mut map,
        "secret",
        safety::is_secret_arg(path, argument.get_long()),
    );
    insert_vec(&mut map, "value_names", &value_names);
    insert_opt(
        &mut map,
        "min_values",
        (range.min_values() > 0).then_some(range.min_values()),
    );
    insert_opt(
        &mut map,
        "max_values",
        (range.max_values() > 0 && range.max_values() != usize::MAX).then_some(range.max_values()),
    );
    insert_true(
        &mut map,
        "repeatable",
        matches!(argument.get_action(), ArgAction::Append | ArgAction::Count),
    );
    insert_opt(
        &mut map,
        "value_delimiter",
        argument.get_value_delimiter().map(|d| d.to_string()),
    );
    insert_vec(&mut map, "defaults", &defaults);
    insert_vec(&mut map, "possible_values", &choices);
    if !descriptions.is_empty() {
        map.insert("value_descriptions".to_owned(), json!(descriptions));
    }
    insert_vec(&mut map, "conflicts", &conflicts);
    Value::Object(map)
}

fn insert_opt<T: serde::Serialize>(
    map: &mut serde_json::Map<String, Value>,
    key: &str,
    value: Option<T>,
) {
    if let Some(value) = value {
        map.insert(key.to_owned(), json!(value));
    }
}

fn insert_true(map: &mut serde_json::Map<String, Value>, key: &str, flag: bool) {
    if flag {
        map.insert(key.to_owned(), Value::Bool(true));
    }
}

fn insert_vec<T: serde::Serialize>(
    map: &mut serde_json::Map<String, Value>,
    key: &str,
    items: &[T],
) {
    if !items.is_empty() {
        map.insert(key.to_owned(), json!(items));
    }
}


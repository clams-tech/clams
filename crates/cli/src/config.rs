#![doc = "Offline field references and editable examples for structured command inputs."]

mod decode;
mod policy;
pub(crate) use decode::{InputFault, decode};
mod reference;

use crate::storage::{CliResult, Output, output, record_output};
use clap::Args;
use reference::Reference;
use serde::Serialize;
use std::fmt::Write as _;

#[derive(Args)]
#[command(
    after_help = "Examples:\n  clams-cli config connection add xpub\n  clams-cli config connection import custom --example > mapping.json\n  clams-cli config connection policy set --json\n  clams-cli config journals issues resolve --input allocation\n  clams-cli config asset add\n\nSupported paths are connection add KIND, connection import custom, connection policy set, journals issues resolve, asset add and asset update. For command flags and defaults, use clams-cli spec COMMAND. No book is needed. --json returns clams.config.v1. --example prints only the example input, ready to redirect to a file and edit. Replace placeholders before using it. For connection kinds, run clams-cli connection add --help."
)]
pub(crate) struct ConfigArgs {
    #[doc = "Command whose input you want to prepare, e.g. connection add xpub."]
    #[arg(required = true, num_args = 1.., value_name = "COMMAND")]
    path: Vec<String>,
    #[doc = "For custom imports, select exchange, gemini, kraken, phoenix, river, lightning, onchain or liquid. For issue resolution, select spend-set or allocation."]
    #[arg(long)]
    input: Option<String>,
    #[doc = "Write just the example JSON to stdout."]
    #[arg(long, conflicts_with = "plain")]
    example: bool,
}

#[derive(Clone, Copy)]
enum Topic<'a> {
    Connection(&'a str),
    Mapping,
    Policy,
    Issue,
    Asset,
}

fn topic<'a>(path: &[&'a str]) -> Option<Topic<'a>> {
    match path {
        ["connection", "add", kind] => Some(Topic::Connection(kind)),
        ["connection", "import", "custom"] => Some(Topic::Mapping),
        ["connection", "policy", "set"] => Some(Topic::Policy),
        ["journals", "issues", "resolve"] => Some(Topic::Issue),
        ["asset", "add" | "update"] => Some(Topic::Asset),
        _ => None,
    }
}

pub(crate) fn supports(path: &[&str]) -> bool {
    topic(path).is_some()
}

pub(crate) fn run(args: &ConfigArgs) -> CliResult<Output> {
    let path: Vec<_> = args.path.iter().map(String::as_str).collect();
    let topic = topic(&path).ok_or("no configuration reference for this command; run clams-cli config --help for the supported paths")?;
    if args.input.is_some() && !matches!(topic, Topic::Issue | Topic::Mapping) {
        return Err(
            "--input selects a custom import mapping or journals issues resolve file; omit it for this command".into(),
        );
    }
    let guide = guide(topic, args.input.as_deref())?;
    if args.example {
        let example = &guide.example_configuration;
        if example.is_null() {
            return Err(guide.description.into());
        }
        return output(serde_json::to_string_pretty(example)?, example);
    }
    record_output(
        render(&guide)?,
        GuideOutput {
            schema: "clams.config.v1",
            command: path,
            guide,
        },
    )
}

#[derive(Serialize)]
struct GuideOutput<'a> {
    schema: &'static str,
    command: Vec<&'a str>,
    #[serde(flatten)]
    guide: Reference,
}

fn guide(topic: Topic<'_>, input: Option<&str>) -> CliResult<Reference> {
    Ok(match topic {
        Topic::Connection(kind) => reference::connection(kind).map_err(crate::failure::context(
            "unknown configuration kind; run clams-cli connection add --help",
        ))?,
        Topic::Mapping => reference::mapping(input)?,
        Topic::Policy => policy::connection(),
        Topic::Issue => policy::issue(input)?,
        Topic::Asset => policy::asset(),
    })
}

fn render(guide: &Reference) -> CliResult<String> {
    let mut text = guide.description.clone();
    if let Some(csv) = guide.example_csv {
        write!(text, "\n\nExample CSV\n{csv}")?;
    }
    if let Some(input) = &guide.example_json_input {
        write!(
            text,
            "\n\nExample JSON input\n{}",
            serde_json::to_string_pretty(input)?
        )?;
    }
    if !guide.example_configuration.is_null() {
        write!(
            text,
            "\n\nExample JSON\n{}",
            serde_json::to_string_pretty(&guide.example_configuration)?
        )?;
    }
    for field in &guide.fields {
        let usage = match (field.required_when, field.required) {
            (Some(condition), _) => format!("required when {condition}"),
            (None, true) => "required".into(),
            (None, false) => "optional".into(),
        };
        write!(
            text,
            "\n\n{} ({usage})\n  {}\n  Type: {}",
            field.path, field.description, field.kind
        )?;
        if !field.choices.is_empty() {
            write!(text, "\n  Choices: {}", field.choices.join(", "))?;
        }
        if let Some(default) = &field.default {
            write!(text, "\n  Default: {default}")?;
        }
    }
    Ok(text)
}

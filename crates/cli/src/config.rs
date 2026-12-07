#![doc = "Offline field references and editable examples for structured command inputs."]

mod decode;
mod guide;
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
    after_help = "Examples:\n  clams config guide\n  clams config connection add xpub\n  clams config connection add lnd --input lnc-pairing --example\n  clams config connection import --example > mapping.json\n  clams config connection policy set --json\n  clams config journals issues resolve --input allocation\n  clams config asset add\n\nSupported paths are guide (optional book customization features), connection add KIND (add --input lnc-pairing for LND LNC pairing files), connection update, connection import, connection policy set, journals issues resolve, asset add and asset update. For command flags and defaults, use clams spec COMMAND. No book is needed. --json returns clams.config.v1. --example prints only the example input, ready to redirect to a file and edit. Replace placeholders before using it. For connection kinds, run clams connection add --help."
)]
pub(crate) struct ConfigArgs {
    #[doc = "Command whose input you want to prepare, e.g. connection add xpub. Omit to list all topics."]
    #[arg(num_args = 0.., value_name = "COMMAND")]
    path: Vec<String>,
    #[doc = "For custom imports, select exchange, gemini, kraken, phoenix, river, lightning, onchain or liquid. For issue resolution, select spend-set or allocation. For connection add lnd, select lnc-pairing."]
    #[arg(long)]
    input: Option<String>,
    #[doc = "Write just the example JSON to stdout."]
    #[arg(long, conflicts_with = "plain")]
    example: bool,
}

#[derive(Clone, Copy)]
enum Topic<'a> {
    Guide,
    Connection(&'a str),
    ConnectionUpdate,
    Mapping,
    Policy,
    Issue,
    Asset,
}

fn topic<'a>(path: &[&'a str]) -> Option<Topic<'a>> {
    match path {
        ["guide"] => Some(Topic::Guide),
        ["connection", "add", kind] => Some(Topic::Connection(kind)),
        ["connection", "update"] => Some(Topic::ConnectionUpdate),
        ["connection", "import"] => Some(Topic::Mapping),
        ["connection", "policy", "set"] => Some(Topic::Policy),
        ["journals", "issues", "resolve"] => Some(Topic::Issue),
        ["asset", "add" | "update"] => Some(Topic::Asset),
        _ => None,
    }
}

pub(crate) fn reference_command(path: &[&str]) -> Option<String> {
    match path {
        ["connection", "add", "custom"] => Some("clams config connection import".to_owned()),
        [
            "connection",
            "add",
            "core-ln" | "lnd" | "phoenixd" | "xpub" | "descriptor" | "address"
            | "liquid-descriptor",
        ]
        | ["connection", "update" | "import"]
        | ["connection", "policy", "set"]
        | ["journals", "issues", "resolve"]
        | ["asset", "add" | "update"] => Some(format!("clams config {}", path.join(" "))),
        _ => None,
    }
}

pub(crate) fn run(args: &ConfigArgs) -> CliResult<Output> {
    let path: Vec<_> = args.path.iter().map(String::as_str).collect();
    if path.is_empty() {
        return list_topics();
    }
    let topic = topic(&path).ok_or(
        "no configuration reference for this command; run clams config to list supported topics",
    )?;
    if args.input.is_some()
        && !matches!(
            topic,
            Topic::Issue | Topic::Mapping | Topic::Connection("lnd")
        )
    {
        return Err(
            "--input selects a connection add lnd file (lnc-pairing), a custom import mapping, or a journals issues resolve file; omit it for this command".into(),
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

fn list_topics() -> CliResult<Output> {
    const TOPICS: &[(&str, &str)] = &[
        ("guide", "Optional book customization features"),
        (
            "connection add core-ln",
            "Core Lightning connection settings",
        ),
        (
            "connection add lnd",
            "LND connection settings (add --input lnc-pairing for LNC)",
        ),
        ("connection add phoenixd", "Phoenixd connection settings"),
        ("connection add xpub", "Bitcoin xpub wallet settings"),
        (
            "connection add descriptor",
            "Bitcoin output descriptor wallet settings",
        ),
        ("connection add address", "Bitcoin address wallet settings"),
        (
            "connection add liquid-descriptor",
            "Liquid confidential descriptor wallet settings",
        ),
        ("connection update", "Connection update settings"),
        (
            "connection import",
            "Custom CSV/statement mapping (supports --input)",
        ),
        (
            "connection policy set",
            "Per-connection accounting policy JSON",
        ),
        (
            "journals issues resolve",
            "Journal issue resolution input (supports --input)",
        ),
        ("asset add", "Custom asset registration input"),
        ("asset update", "Custom asset update input"),
    ];
    let rows: Vec<Vec<String>> = TOPICS
        .iter()
        .map(|(cmd, desc)| vec![format!("clams config {cmd}"), (*desc).to_owned()])
        .collect();
    let json_topics: Vec<serde_json::Value> = TOPICS
        .iter()
        .map(|(cmd, desc)| {
            serde_json::json!({
                "topic": cmd,
                "command": format!("clams config {cmd}"),
                "description": desc,
            })
        })
        .collect();
    record_output(
        crate::table::render(&["Topic", "Description"], &rows),
        serde_json::json!({
            "schema": "clams.config-topics.v1",
            "topics": json_topics,
        }),
    )
}

fn guide(topic: Topic<'_>, input: Option<&str>) -> CliResult<Reference> {
    Ok(match topic {
        Topic::Guide => guide::customization_guide(),
        Topic::Connection(kind) => reference::connection(kind, input)?,
        Topic::ConnectionUpdate => reference::connection_update(),
        Topic::Mapping => reference::mapping(input)?,
        Topic::Policy => policy::connection(),
        Topic::Issue => policy::issue(input)?,
        Topic::Asset => policy::asset(),
    })
}

fn render(guide: &Reference) -> CliResult<String> {
    let mut text = guide.description.clone();
    if let Some(onboarding) = &guide.onboarding {
        write!(
            text,
            "\n\nRecommended command\n  {}",
            onboarding.recommended_command
        )?;
        write_list(&mut text, "Prerequisites", onboarding.prerequisites)?;
        write_list(&mut text, "Credentials", onboarding.credentials)?;
        write_list(
            &mut text,
            "Optional customizations",
            onboarding.optional_customizations,
        )?;
    }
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

fn write_list(text: &mut String, heading: &str, items: &[&str]) -> CliResult<()> {
    if items.is_empty() {
        return Ok(());
    }
    write!(text, "\n\n{heading}")?;
    for item in items {
        write!(text, "\n  - {item}")?;
    }
    Ok(())
}

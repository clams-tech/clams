#![doc = "Decodes structured CLI inputs and reports only documented field paths on failure."]

use super::{guide, reference::Field, topic};
use crate::{failure::context, storage::CliResult};
use clams_source::JsonFault;
use serde::de::DeserializeOwned;
use serde_path_to_error::{Path, Segment};
use std::{error::Error, fmt};

#[derive(Debug)]
pub(crate) struct InputFault {
    pub(crate) field: String,
    pub(crate) hint: String,
    choices: &'static [&'static str],
    fault: JsonFault,
}

impl fmt::Display for InputFault {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.field.is_empty() {
            write!(out, "{}: ", self.field)?;
        }
        write!(out, "{}", self.fault)?;
        if !self.choices.is_empty() {
            write!(out, "; choose {}", self.choices.join(", "))?;
        }
        write!(out, "; run {}", self.hint)
    }
}

impl Error for InputFault {}

pub(crate) fn decode<T: DeserializeOwned>(
    bytes: &[u8],
    name: &str,
    command: &[&str],
    input: Option<&str>,
) -> CliResult<T> {
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let mut track = serde_path_to_error::Track::new();
    let tracked = serde_path_to_error::Deserializer::new(&mut decoder, &mut track);
    let result = T::deserialize(tracked).and_then(|value| decoder.end().map(|()| value));
    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            let reference = guide(
                topic(command).ok_or("unknown configuration reference")?,
                input,
            )?;
            let fault = JsonFault::from(&error);
            let (field, choices) =
                documented_path(&track.path(), &reference.fields, fault.declared_field());
            let mut hint = format!("clams-cli config {}", command.join(" "));
            if let Some(input) = input {
                hint.push_str(" --input ");
                hint.push_str(input);
            }
            Err(context(format!("invalid {name} JSON"))(InputFault {
                field,
                hint,
                choices,
                fault,
            }))
        }
    }
}

fn documented_path(
    path: &Path,
    fields: &[Field],
    missing: Option<&str>,
) -> (String, &'static [&'static str]) {
    let mut pattern = String::new();
    let mut display = String::new();
    let mut choices = &[][..];
    let segments = path.iter().map(|part| match part {
        Segment::Seq { index } => ("[]".to_owned(), format!("[{index}]")),
        Segment::Map { key } => (format!(".{key}"), format!(".{key}")),
        Segment::Enum { variant } => (format!(".{variant}"), format!(".{variant}")),
        Segment::Unknown => (String::new(), String::new()),
    });
    for (step, shown) in
        segments.chain(missing.map(|name| (format!(".{name}"), format!(".{name}"))))
    {
        pattern.push_str(if pattern.is_empty() {
            step.trim_start_matches('.')
        } else {
            &step
        });
        if step.is_empty()
            || !fields.iter().any(|f| {
                f.path == pattern
                    || f.path
                        .strip_prefix(&pattern)
                        .is_some_and(|suffix| suffix.starts_with(['.', '[']))
            })
        {
            break;
        }
        display.push_str(if display.is_empty() {
            shown.trim_start_matches('.')
        } else {
            &shown
        });
        choices = fields
            .iter()
            .find(|f| f.path == pattern)
            .map_or(&[], |f| f.choices);
    }
    (display, choices)
}

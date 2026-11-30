#![doc = r" Free-text values the user typed on the command line, masked wherever they reappear in logged"]
#![doc = r" text, so a label or selector echoed unquoted in an error message never reaches the log."]

use std::path::Path;

use clap::{ArgMatches, Command, parser::ValueSource};

use super::mask::{Kind, Masker};

#[doc = r" Shortest typed value that is masked; shorter values are units and counts such as `1h`."]
const MIN_CHARS: usize = 3;

#[doc = r" Longest value of a public argument that stays readable; mnemonics, keys and credentials"]
#[doc = r" pasted into the wrong argument are longer or contain spaces."]
const MAX_VOCABULARY_CHARS: usize = 16;

#[doc = r" Value names of arguments whose values are public vocabulary (currency and asset codes,"]
#[doc = r" networks, kinds, periods, counts) rather than the user's own labels, paths or data. A value"]
#[doc = r" name does not validate its input, so such a value stays readable only when it is also shaped"]
#[doc = r" like vocabulary; see [`is_vocabulary`]."]
const PUBLIC_VALUE_NAMES: &[&str] = &[
    "AGE",
    "BOOL",
    "BYTES",
    "CODE",
    "CODES",
    "CODE_OR_UUID",
    "COUNT",
    "FORMAT",
    "INDEX",
    "INTERVAL",
    "KIND",
    "LEVEL",
    "METHOD",
    "METRIC",
    "MILLIS",
    "MODE",
    "NETWORK",
    "PERIOD",
    "SECONDS",
    "SIZE",
    "UNIX_SECONDS",
    "YEAR",
    "ZONE",
];

#[doc = r" Each typed value with the kind it is masked as, longest first so a value inside a longer"]
#[doc = r" one never splits it."]
#[derive(Default)]
pub(crate) struct TypedValues(Vec<(String, Kind)>);

impl TypedValues {
    #[doc = r" Collects the values given on the command line for arguments without a fixed set of"]
    #[doc = r" choices or a public value name, at every subcommand level, leaving out numbers, UUIDs"]
    #[doc = r" and very short values, plus `paths` (the resolved book and Clams home), which may come from"]
    #[doc = r" the environment and contain spaces the scrubber would split at."]
    pub(super) fn from_matches(command: &Command, matches: &ArgMatches, paths: &[&Path]) -> Self {
        let mut values: Vec<(String, Kind)> = paths
            .iter()
            .map(|path| (path.display().to_string(), Kind::Path))
            .filter(|(path, _)| is_private(path))
            .collect();
        collect(command, matches, &mut values);
        values.sort_by(|(left, _), (right, _)| right.len().cmp(&left.len()).then(left.cmp(right)));
        values.dedup_by(|(left, _), (right, _)| left == right);
        Self(values)
    }

    #[doc = r" Replaces every whole-word occurrence of a typed value in `text` with its mask."]
    pub(super) fn mask(&self, text: &str, masker: &Masker) -> String {
        let mut result = text.to_owned();
        for (value, kind) in &self.0 {
            if result.contains(value.as_str()) {
                result = replace_words(&result, value, &masker.mask(*kind, value));
            }
        }
        result
    }
}

fn collect(command: &Command, matches: &ArgMatches, values: &mut Vec<(String, Kind)>) {
    for arg in command.get_arguments() {
        let id = arg.get_id().as_str();
        let public = arg.get_value_names().is_some_and(|names| {
            names
                .iter()
                .any(|name| PUBLIC_VALUE_NAMES.contains(&name.as_str()))
        });
        if !arg.get_possible_values().is_empty()
            || matches.value_source(id) != Some(ValueSource::CommandLine)
        {
            continue;
        }
        if let Ok(Some(raw)) = matches.try_get_raw(id) {
            values.extend(
                raw.filter_map(|value| value.to_str())
                    .filter(|value| is_private(value) && !(public && is_vocabulary(value)))
                    .map(|value| {
                        let kind = if value.contains('/') || value.contains('\\') {
                            Kind::Path
                        } else {
                            Kind::Label
                        };
                        (value.to_owned(), kind)
                    }),
            );
        }
    }
    if let Some((name, child)) = matches.subcommand()
        && let Some(subcommand) = command.find_subcommand(name)
    {
        collect(subcommand, child, values);
    }
}

#[doc = r" A single short word of letters, digits and `-_.:`, as codes, networks and periods are."]
fn is_vocabulary(value: &str) -> bool {
    value.chars().count() <= MAX_VOCABULARY_CHARS
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_.:".contains(character))
}

fn is_private(value: &str) -> bool {
    value.chars().count() >= MIN_CHARS
        && !value
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.')
        && clams_ledger::Uuid::parse_str(value).is_err()
}

#[doc = r" Replaces occurrences of `value` that are not part of a longer word."]
fn replace_words(text: &str, value: &str, mask: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find(value) {
        let (before, from_value) = rest.split_at(index);
        let after = from_value.strip_prefix(value).unwrap_or_default();
        let previous = before
            .chars()
            .next_back()
            .or_else(|| output.chars().next_back());
        let bounded = previous.is_none_or(|character| !character.is_alphanumeric())
            && after
                .chars()
                .next()
                .is_none_or(|character| !character.is_alphanumeric());
        output.push_str(before);
        output.push_str(if bounded { mask } else { value });
        rest = after;
    }
    output.push_str(rest);
    output
}

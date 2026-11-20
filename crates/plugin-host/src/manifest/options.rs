#![doc = r" The options a report plugin's manifest declares, and the user's `NAME=VALUE` choices validated against them into the values the plugin receives."]

mod error;

use serde::Deserialize;

pub use error::{Declared, OptionDeclarationError, OptionError};

#[doc = r" Most options one report manifest may declare."]
pub const MAX_OPTIONS: usize = 16;
#[doc = r" Longest option name, in bytes."]
pub const MAX_OPTION_NAME_BYTES: usize = 64;
#[doc = r" Longest option description, in bytes."]
pub const MAX_OPTION_DESCRIPTION_BYTES: usize = 256;
#[doc = r" Longest `string` value or `string-list` item, in bytes."]
pub const MAX_OPTION_TEXT_BYTES: usize = 1024;
#[doc = r" Most items of one `string-list` value."]
pub const MAX_OPTION_ITEMS: usize = 256;

#[doc = r" What kind of value an option takes."]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    #[doc = r" One string."]
    String,
    #[doc = r" Comma-separated strings, possibly none."]
    StringList,
    #[doc = r" `true` or `false`."]
    Bool,
}

impl OptionKind {
    #[doc = r" The manifest name: `string`, `string-list` or `bool`."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::StringList => "string-list",
            Self::Bool => "bool",
        }
    }
}

#[doc = r" A validated option value."]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum OptionValue {
    #[doc = r" A `string` value."]
    Text(String),
    #[doc = r" A `string-list` value, in the order given."]
    TextList(Vec<String>),
    #[doc = r" A `bool` value."]
    Flag(bool),
}

#[doc = r" One option and its value, as the plugin receives it."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginOption {
    #[doc = r" The declared name."]
    pub name: String,
    #[doc = r" The given or default value."]
    pub value: OptionValue,
}

#[doc = r" One option a manifest declares."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionDeclaration {
    name: String,
    description: String,
    kind: OptionKind,
    presence: Presence,
}

#[doc = r" What happens when the user does not give an option."]
#[derive(Clone, Debug, PartialEq, Eq)]
enum Presence {
    Required,
    Default(OptionValue),
    Optional,
}

#[doc = r" One `[[options]]` table as written."]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawOption {
    name: String,
    description: String,
    kind: String,
    required: Option<bool>,
    default: Option<toml::Value>,
}

fn valid_name(name: &str) -> bool {
    (1..=MAX_OPTION_NAME_BYTES).contains(&name.len())
        && name
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn valid_text(text: &str) -> bool {
    (1..=MAX_OPTION_TEXT_BYTES).contains(&text.len())
}

fn default_value(kind: OptionKind, value: &toml::Value) -> Option<OptionValue> {
    match kind {
        OptionKind::String => value
            .as_str()
            .filter(|text| valid_text(text))
            .map(|text| OptionValue::Text(text.to_owned())),
        OptionKind::StringList => {
            let items = value.as_array()?;
            if items.len() > MAX_OPTION_ITEMS {
                return None;
            }
            items
                .iter()
                .map(|item| {
                    item.as_str()
                        .filter(|text| valid_text(text) && !text.contains(','))
                        .map(str::to_owned)
                })
                .collect::<Option<Vec<_>>>()
                .map(OptionValue::TextList)
        }
        OptionKind::Bool => value.as_bool().map(OptionValue::Flag),
    }
}

impl RawOption {
    fn parse(self) -> Result<OptionDeclaration, OptionDeclarationError> {
        let name = self.name;
        if !valid_name(&name) {
            return Err(OptionDeclarationError::Name(name));
        }
        if !(1..=MAX_OPTION_DESCRIPTION_BYTES).contains(&self.description.len())
            || !self
                .description
                .bytes()
                .all(|byte| byte == b' ' || byte.is_ascii_graphic())
        {
            return Err(OptionDeclarationError::Description(name));
        }
        let kind = match self.kind.as_str() {
            "string" => OptionKind::String,
            "string-list" => OptionKind::StringList,
            "bool" => OptionKind::Bool,
            _ => return Err(OptionDeclarationError::Kind(name)),
        };
        let presence = match (self.required.unwrap_or(false), self.default) {
            (true, Some(_)) => return Err(OptionDeclarationError::RequiredDefault(name)),
            (true, None) => Presence::Required,
            (false, None) => Presence::Optional,
            (false, Some(value)) => Presence::Default(
                default_value(kind, &value)
                    .ok_or_else(|| OptionDeclarationError::Default(name.clone(), kind.as_str()))?,
            ),
        };
        Ok(OptionDeclaration {
            name,
            description: self.description,
            kind,
            presence,
        })
    }
}

#[doc = r" Validates a manifest's `options` array."]
pub(super) fn declarations(
    raw: Option<Vec<RawOption>>,
) -> Result<Vec<OptionDeclaration>, OptionDeclarationError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    if raw.is_empty() || raw.len() > MAX_OPTIONS {
        return Err(OptionDeclarationError::Count);
    }
    let mut declared: Vec<OptionDeclaration> = Vec::with_capacity(raw.len());
    for option in raw {
        let option = option.parse()?;
        if declared.iter().any(|other| other.name == option.name) {
            return Err(OptionDeclarationError::Duplicate(option.name));
        }
        declared.push(option);
    }
    Ok(declared)
}

impl OptionDeclaration {
    #[doc = r" The option's name."]
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[doc = r" What the option means, as the manifest describes it."]
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    #[doc = r" The kind of value it takes."]
    #[must_use]
    pub const fn kind(&self) -> OptionKind {
        self.kind
    }

    #[doc = "Whether the user must give this option for every export."]
    #[must_use]
    pub const fn required(&self) -> bool {
        matches!(self.presence, Presence::Required)
    }

    #[doc = "The value the plugin receives when this option is omitted, if it declares a default."]
    #[must_use]
    pub const fn default_value(&self) -> Option<&OptionValue> {
        match &self.presence {
            Presence::Default(value) => Some(value),
            Presence::Required | Presence::Optional => None,
        }
    }

    #[doc = "The option name, value kind, omission behavior and purpose shown to the user."]
    #[must_use]
    pub fn summary(&self) -> String {
        let presence = match &self.presence {
            Presence::Required => "required".to_owned(),
            Presence::Optional => "optional".to_owned(),
            Presence::Default(value) => format!("default {}", value_text(value)),
        };
        format!(
            "{} ({}, {presence}): {}",
            self.name,
            self.kind.as_str(),
            self.description
        )
    }

    fn value(&self, text: &str) -> Result<OptionValue, &'static str> {
        match self.kind {
            OptionKind::String if valid_text(text) => Ok(OptionValue::Text(text.to_owned())),
            OptionKind::String => Err("a string of 1 to 1024 bytes"),
            OptionKind::StringList if text.is_empty() => Ok(OptionValue::TextList(Vec::new())),
            OptionKind::StringList => {
                let items: Vec<String> = text.split(',').map(str::to_owned).collect();
                if items.len() > MAX_OPTION_ITEMS || !items.iter().all(|item| valid_text(item)) {
                    return Err("up to 256 comma-separated items of 1 to 1024 bytes each");
                }
                Ok(OptionValue::TextList(items))
            }
            OptionKind::Bool => match text {
                "true" => Ok(OptionValue::Flag(true)),
                "false" => Ok(OptionValue::Flag(false)),
                _ => Err("true or false"),
            },
        }
    }
}

fn value_text(value: &OptionValue) -> String {
    match value {
        OptionValue::Text(text) => text.clone(),
        OptionValue::TextList(items) if items.is_empty() => "none".to_owned(),
        OptionValue::TextList(items) => items.join(","),
        OptionValue::Flag(flag) => flag.to_string(),
    }
}

fn declared(options: &[OptionDeclaration]) -> Declared {
    if options.is_empty() {
        return Declared::new("no options".to_owned());
    }
    Declared::new(
        options
            .iter()
            .map(OptionDeclaration::summary)
            .collect::<Vec<_>>()
            .join("; "),
    )
}

#[doc = r" Validates the user's `NAME=VALUE` choices for `plugin` against `options`, returning every"]
#[doc = r" declared option that has a value, given or default, in declaration order."]
pub(super) fn resolve(
    plugin: &str,
    options: &[OptionDeclaration],
    given: &[String],
) -> Result<Vec<PluginOption>, OptionError> {
    let mut chosen: Vec<(&str, &str)> = Vec::with_capacity(given.len());
    for choice in given {
        let Some((name, value)) = choice.split_once('=') else {
            return Err(OptionError::Syntax {
                plugin: plugin.to_owned(),
                given: choice.clone(),
                declared: declared(options),
            });
        };
        if !options.iter().any(|option| option.name == name) {
            return Err(OptionError::Unknown {
                plugin: plugin.to_owned(),
                name: name.to_owned(),
                declared: declared(options),
            });
        }
        if chosen.iter().any(|(other, _)| *other == name) {
            return Err(OptionError::Repeated {
                plugin: plugin.to_owned(),
                name: name.to_owned(),
                declared: declared(options),
            });
        }
        chosen.push((name, value));
    }
    let mut resolved = Vec::with_capacity(options.len());
    for option in options {
        let given = chosen
            .iter()
            .find(|(name, _)| *name == option.name)
            .map(|(_, value)| *value);
        let value = match (given, &option.presence) {
            (Some(text), _) => option.value(text).map_err(|rule| OptionError::Value {
                plugin: plugin.to_owned(),
                name: option.name.clone(),
                value: text.to_owned(),
                kind: option.kind,
                rule,
                declared: declared(options),
            })?,
            (None, Presence::Default(value)) => value.clone(),
            (None, Presence::Optional) => continue,
            (None, Presence::Required) => {
                return Err(OptionError::Missing {
                    plugin: plugin.to_owned(),
                    name: option.name.clone(),
                    declared: declared(options),
                });
            }
        };
        resolved.push(PluginOption {
            name: option.name.clone(),
            value,
        });
    }
    Ok(resolved)
}

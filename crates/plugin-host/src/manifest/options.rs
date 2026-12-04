#![doc = r" The options a plugin's manifest declares, and the user's `NAME=VALUE` choices validated against them into the values the plugin receives."]

mod error;
mod value;

use serde::Deserialize;

pub use error::{Declared, OptionDeclarationError, OptionError};
pub use value::{MAX_CHOICE_BYTES, MAX_OPTION_CHOICES};

#[doc = r" Most options one plugin manifest may declare."]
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
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    #[doc = r" One string."]
    String,
    #[doc = r" Comma-separated strings, possibly none."]
    StringList,
    #[doc = r" `true` or `false`."]
    Bool,
    #[doc = r" One string chosen from the option's declared `choices` list."]
    Choices,
    #[doc = r" A signed 64-bit integer."]
    Integer,
    #[doc = r" An exact base-10 decimal string."]
    Decimal,
    #[doc = r" A calendar date in `YYYY-MM-DD` format."]
    Date,
}

impl OptionKind {
    #[doc = r" The manifest name: `string`, `string-list`, `bool`, `choices`, `integer`, `decimal` or `date`."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::StringList => "string-list",
            Self::Bool => "bool",
            Self::Choices => "choices",
            Self::Integer => "integer",
            Self::Decimal => "decimal",
            Self::Date => "date",
        }
    }
}

#[doc = r" A validated option value."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum OptionValue {
    #[doc = r" A `string` or `choices` value."]
    Text(String),
    #[doc = r" A `string-list` value, in the order given."]
    TextList(Vec<String>),
    #[doc = r" A `bool` value."]
    Flag(bool),
    #[doc = r" An `integer` value."]
    Integer(i64),
    #[doc = r" A `decimal` value."]
    Decimal(String),
    #[doc = r" A `date` value (`YYYY-MM-DD`)."]
    Date(String),
}

impl OptionValue {
    #[doc = r" The value as `NAME=VALUE` text spells it: a `string-list` joins its items with commas"]
    #[doc = r" (none is empty), a `bool` is `true` or `false`, and a number is plain decimal."]
    #[must_use]
    pub fn input_text(&self) -> String {
        value::input_text(self)
    }
}

#[doc = r" One option and its value, as the plugin receives it."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginOption {
    #[doc = r" The declared name."]
    pub name: String,
    #[doc = r" The given or default value."]
    pub value: OptionValue,
}

impl PluginOption {
    #[doc = r" Constructs a resolved plugin option pairing `name` with `value`."]
    #[must_use]
    pub fn new(name: impl Into<String>, value: OptionValue) -> Self {
        Self {
            name: name.into(),
            value,
        }
    }
}

#[doc = r" One option a manifest declares."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionDeclaration {
    name: String,
    description: String,
    kind: OptionKind,
    choices: Vec<String>,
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
pub(super) struct RawOption {
    name: String,
    description: String,
    kind: String,
    choices: Option<Vec<String>>,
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

fn parse_kind(kind: &str) -> Option<OptionKind> {
    match kind {
        "string" => Some(OptionKind::String),
        "string-list" => Some(OptionKind::StringList),
        "bool" => Some(OptionKind::Bool),
        "choices" => Some(OptionKind::Choices),
        "integer" => Some(OptionKind::Integer),
        "decimal" => Some(OptionKind::Decimal),
        "date" => Some(OptionKind::Date),
        _ => None,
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
        let kind =
            parse_kind(&self.kind).ok_or_else(|| OptionDeclarationError::Kind(name.clone()))?;
        let choices = match (kind, self.choices) {
            (OptionKind::Choices, Some(raw)) => value::parse_choices(raw)
                .ok_or_else(|| OptionDeclarationError::Choices(name.clone()))?,
            (OptionKind::Choices, None) | (_, Some(_)) => {
                return Err(OptionDeclarationError::Choices(name));
            }
            (_, None) => Vec::new(),
        };
        let presence = match (self.required.unwrap_or(false), self.default) {
            (true, Some(_)) => return Err(OptionDeclarationError::RequiredDefault(name)),
            (true, None) => Presence::Required,
            (false, None) => Presence::Optional,
            (false, Some(default_toml)) => Presence::Default(
                value::default_value(kind, &choices, &default_toml)
                    .ok_or_else(|| OptionDeclarationError::Default(name.clone(), kind.as_str()))?,
            ),
        };
        Ok(OptionDeclaration {
            name,
            description: self.description,
            kind,
            choices,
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

    #[doc = r" The allowed values when `kind()` is [`OptionKind::Choices`]; empty otherwise."]
    #[must_use]
    pub fn choices(&self) -> &[String] {
        &self.choices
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
            Presence::Default(val) => format!("default {}", value::value_text(val)),
        };
        let kind = if self.choices.is_empty() {
            self.kind.as_str().to_owned()
        } else {
            format!("{} [{}]", self.kind.as_str(), self.choices.join("|"))
        };
        format!("{} ({kind}, {presence}): {}", self.name, self.description)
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
pub(crate) fn resolve(
    plugin: &str,
    options: &[OptionDeclaration],
    given: &[String],
) -> Result<Vec<PluginOption>, OptionError> {
    let mut chosen: Vec<(&str, &str)> = Vec::with_capacity(given.len());
    for choice in given {
        let Some((name, val)) = choice.split_once('=') else {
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
        chosen.push((name, val));
    }
    let mut resolved = Vec::with_capacity(options.len());
    for option in options {
        let given = chosen
            .iter()
            .find(|(name, _)| *name == option.name)
            .map(|(_, val)| *val);
        let resolved_value =
            match (given, &option.presence) {
                (Some(text), _) => value::parse_runtime(option.kind, &option.choices, text)
                    .map_err(|rule| OptionError::Value {
                        plugin: plugin.to_owned(),
                        name: option.name.clone(),
                        value: text.to_owned(),
                        kind: option.kind,
                        rule,
                        declared: declared(options),
                    })?,
                (None, Presence::Default(val)) => val.clone(),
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
            value: resolved_value,
        });
    }
    Ok(resolved)
}

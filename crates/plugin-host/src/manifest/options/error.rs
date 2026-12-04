#![doc = r" Why a manifest's option declarations or the user's option choices were refused."]

use std::fmt;

use super::{MAX_OPTION_DESCRIPTION_BYTES, MAX_OPTION_NAME_BYTES, MAX_OPTIONS, OptionKind};

#[doc = r" Why a manifest's `options` were rejected."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OptionDeclarationError {
    #[doc = r" The list is empty or longer than [`MAX_OPTIONS`]."]
    #[error("a report plugin manifest's options must declare 1 to {MAX_OPTIONS} options")]
    Count,
    #[doc = r" A name breaks the naming rule."]
    #[error(
        "report plugin option name {0} must be 1 to {MAX_OPTION_NAME_BYTES} bytes of lowercase ASCII letters, digits and -, starting with a letter or digit"
    )]
    Name(String),
    #[doc = r" A name appears twice."]
    #[error("report plugin option {0} is declared twice")]
    Duplicate(String),
    #[doc = r" A description is empty, too long or not printable ASCII."]
    #[error(
        "report plugin option {0} needs a description of 1 to {MAX_OPTION_DESCRIPTION_BYTES} bytes of printable ASCII"
    )]
    Description(String),
    #[doc = r" A kind is not one of the supported option kinds."]
    #[error(
        "plugin option {0} must have kind string, string-list, bool, choices, integer, decimal or date"
    )]
    Kind(String),
    #[doc = r" A `choices` option lacks valid distinct choices, or another kind declares `choices`."]
    #[error(
        "plugin option {0} must declare 1 to 32 distinct printable ASCII choices only when kind is choices"
    )]
    Choices(String),
    #[doc = r" An option is both required and defaulted."]
    #[error("report plugin option {0} cannot be required and have a default")]
    RequiredDefault(String),
    #[doc = r" A default is not a valid value of the option's kind."]
    #[error("report plugin option {0} has a default that is not a valid {1} value")]
    Default(String, &'static str),
}

#[doc = r" Why the user's option choices were refused; every message lists the declared options."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OptionError {
    #[doc = r" A choice is not `NAME=VALUE`."]
    #[error("option {given} must be NAME=VALUE; plugin {plugin} declares {declared}")]
    Syntax {
        #[doc = r" The plugin."]
        plugin: String,
        #[doc = r" The choice as given."]
        given: String,
        #[doc = r" The declared options."]
        declared: Declared,
    },
    #[doc = r" A name the manifest does not declare."]
    #[error("plugin {plugin} has no option {name}; it declares {declared}")]
    Unknown {
        #[doc = r" The plugin."]
        plugin: String,
        #[doc = r" The unknown name."]
        name: String,
        #[doc = r" The declared options."]
        declared: Declared,
    },
    #[doc = r" A name given twice."]
    #[error("option {name} is given twice; plugin {plugin} declares {declared}")]
    Repeated {
        #[doc = r" The plugin."]
        plugin: String,
        #[doc = r" The repeated name."]
        name: String,
        #[doc = r" The declared options."]
        declared: Declared,
    },
    #[doc = r" A required option was not given."]
    #[error("plugin {plugin} requires option {name}=VALUE; it declares {declared}")]
    Missing {
        #[doc = r" The plugin."]
        plugin: String,
        #[doc = r" The missing name."]
        name: String,
        #[doc = r" The declared options."]
        declared: Declared,
    },
    #[doc = r" A value is not valid for its kind."]
    #[error(
        "option {name}={value} is not a valid {kind} value: {rule}; plugin {plugin} declares {declared}",
        kind = kind.as_str()
    )]
    Value {
        #[doc = r" The plugin."]
        plugin: String,
        #[doc = r" The option."]
        name: String,
        #[doc = r" The value as given."]
        value: String,
        #[doc = r" The option's kind."]
        kind: OptionKind,
        #[doc = r" What a valid value looks like."]
        rule: &'static str,
        #[doc = r" The declared options."]
        declared: Declared,
    },
}

#[doc = r" Every declared option as `NAME (KIND, required|optional|default VALUE): DESCRIPTION`, for messages."]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared(String);

impl Declared {
    pub(super) const fn new(text: String) -> Self {
        Self(text)
    }
}

impl fmt::Display for Declared {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

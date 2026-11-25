#![doc = r" Log levels: the `CLAMS_LOG` file level and the `logs show --level` filter."]

use std::{error::Error, ffi::OsStr, fmt};

#[doc = r" A log line's severity, from most to least verbose."]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, clap::ValueEnum)]
pub(crate) enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    #[doc = r" The level name as written in each log line."]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }

    #[doc = r" Parses the level name of a written log line."]
    pub(crate) fn from_line(name: &str) -> Option<Self> {
        [Self::Debug, Self::Info, Self::Warn, Self::Error]
            .into_iter()
            .find(|level| level.as_str() == name)
    }

    pub(super) fn of(level: tracing::Level) -> Self {
        if level == tracing::Level::ERROR {
            Self::Error
        } else if level == tracing::Level::WARN {
            Self::Warn
        } else if level == tracing::Level::INFO {
            Self::Info
        } else {
            Self::Debug
        }
    }
}

#[doc = r" A `CLAMS_LOG` value other than debug, info, warn or error."]
#[derive(Debug)]
pub(crate) struct UnsupportedLogLevel(String);

impl fmt::Display for UnsupportedLogLevel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "CLAMS_LOG={} is not supported; set CLAMS_LOG to debug, info, warn or error, or unset it to log at info",
            self.0
        )
    }
}

impl Error for UnsupportedLogLevel {}

#[doc = r" Returns the file level selected by a `CLAMS_LOG` value; unset means info."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`UnsupportedLogLevel`] for any other value; the command must not run."]
pub(super) fn from_setting(setting: Option<&OsStr>) -> Result<LogLevel, UnsupportedLogLevel> {
    let Some(value) = setting else {
        return Ok(LogLevel::Info);
    };
    match value.to_str() {
        Some("debug") => Ok(LogLevel::Debug),
        Some("info") => Ok(LogLevel::Info),
        Some("warn") => Ok(LogLevel::Warn),
        Some("error") => Ok(LogLevel::Error),
        Some(_) | None => Err(UnsupportedLogLevel(value.to_string_lossy().into_owned())),
    }
}

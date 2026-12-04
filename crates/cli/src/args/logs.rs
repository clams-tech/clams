#![doc = r" Arguments of the logs commands, which read this machine's redacted log files."]

use std::{path::PathBuf, str::FromStr};

use chrono::TimeDelta;

use clap::{Args, Subcommand};

use crate::logging::LogLevel;

#[derive(Args)]
pub(crate) struct LogsArgs {
    #[command(subcommand)]
    pub command: LogsCommand,
}

#[derive(Subcommand)]
pub(crate) enum LogsCommand {
    #[doc = r" Print the directory that holds the log files."]
    #[command(
        after_help = "Examples:\n  clams logs path\n  open \"$(clams logs path)\"\n\nPrints $CLAMS_HOME/logs ($HOME/.clams/logs by default), which may not exist before the first logged command. --json uses schema clams.logs-path.v1 with directory. Exit 0 means printed; 2 means invalid arguments."
    )]
    Path,
    #[doc = r" Print recent log lines, oldest first."]
    #[command(
        after_help = "Examples:\n  clams logs show\n  clams logs show --since 1h --limit 200\n  clams logs show --since 2d --level warn\n\nPrints at most --limit matching lines (default 100, most recent lines shown oldest first) from the retained daily files, filtered by age and level. Lines are already redacted: private values appear as kind:tag. Human output pages like other long output. --json uses schema clams.logs-show.v1 with lines. Exit 0 means printed, 1 means the log directory could not be read, and 2 means invalid arguments."
    )]
    Show(LogsShowArgs),
    #[doc = r" Write recent log lines to one file to attach to an email or GitHub issue."]
    #[command(
        after_help = "Examples:\n  clams logs export --since 1h --output clams-log.txt\n  clams logs export --since 1d --output - | pbcopy\n\nWrites a header with the Clams version, OS and architecture, then the selected lines. Private values were masked when each line was logged; read the file before sharing it. FILE must not exist. - writes the export to stdout and the receipt to stderr. --json uses schema clams.logs-export.v1 with destination and line_count. Exit 0 means written, 1 means the logs could not be read or FILE could not be created, and 2 means invalid arguments."
    )]
    Export(LogsExportArgs),
}

#[derive(Args)]
pub(crate) struct LogsShowArgs {
    #[command(flatten)]
    pub filter: LogsFilterArgs,
    #[doc = r" Maximum most recent matching lines to print, from 1 through 10000."]
    #[arg(
        long,
        default_value_t = 100,
        value_name = "LINES",
        value_parser = clap::value_parser!(u32).range(1..=10_000)
    )]
    pub limit: u32,
}

#[derive(Args)]
pub(crate) struct LogsFilterArgs {
    #[doc = r" Only lines newer than this age: a whole number of minutes, hours or days, such as 30m, 6h or 2d."]
    #[arg(long, value_name = "AGE")]
    pub since: Option<Age>,
    #[doc = r" Only lines at this level or more severe."]
    #[arg(long, value_enum, value_name = "LEVEL")]
    pub level: Option<LogLevel>,
}

#[derive(Args)]
pub(crate) struct LogsExportArgs {
    #[command(flatten)]
    pub filter: LogsFilterArgs,
    #[doc = r" New file to write, or - for stdout."]
    #[arg(short, long, value_name = "FILE|-")]
    pub output: PathBuf,
}

#[doc = r" A positive age given as a whole number of minutes, hours or days."]
#[derive(Clone, Copy)]
pub(crate) struct Age(TimeDelta);

impl Age {
    pub(crate) const fn delta(self) -> TimeDelta {
        self.0
    }
}

impl FromStr for Age {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || {
            format!(
                "{text} is not an age; use a whole number with m, h or d, such as 30m, 6h or 2d"
            )
        };
        let (number, seconds_per_unit) = if let Some(number) = text.strip_suffix('m') {
            (number, 60)
        } else if let Some(number) = text.strip_suffix('h') {
            (number, 3_600)
        } else if let Some(number) = text.strip_suffix('d') {
            (number, 86_400)
        } else {
            return Err(invalid());
        };
        let count: i64 = number
            .parse()
            .map_err(|error| format!("{}: {error}", invalid()))?;
        match count
            .checked_mul(seconds_per_unit)
            .and_then(TimeDelta::try_seconds)
        {
            Some(delta) if delta > TimeDelta::zero() => Ok(Self(delta)),
            Some(_) | None => Err(invalid()),
        }
    }
}

#![doc = r" The logs commands: print the log directory, show recent lines and export them to a file."]

use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{self, BufRead as _, BufReader, BufWriter, Read as _, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;

use chrono::{DateTime, Utc};
use serde_json::json;

use crate::{
    args::logs::{LogsCommand, LogsExportArgs, LogsFilterArgs, LogsShowArgs},
    logging::{self, LogLevel},
    presentation,
    storage::{CliResult, Output, output, record_output},
};

pub(crate) fn run(command: LogsCommand) -> CliResult<Output> {
    match command {
        LogsCommand::Path => {
            let directory = logging::directory();
            record_output(
                directory.display().to_string(),
                json!({"schema": "clams.logs-path.v1", "directory": directory}),
            )
        }
        LogsCommand::Show(args) => show(&args),
        LogsCommand::Export(args) => export(&args),
    }
}

fn show(args: &LogsShowArgs) -> CliResult<Output> {
    let selection = Selection::new(&args.filter, SystemTime::now())?;
    let limit = usize::try_from(args.limit)?;
    let mut recent = VecDeque::with_capacity(limit);
    selection.visit(|line| {
        if recent.len() == limit {
            recent.pop_front();
        }
        recent.push_back(line.to_owned());
        Ok(())
    })?;
    let json = presentation::json_mode();
    let plain = presentation::plain();
    presentation::stream_stdout(|out| {
        if json {
            out.write_all(br#"{"schema":"clams.logs-show.v1","lines":["#)?;
        }
        let mut separator: &[u8] = b"";
        for (index, line) in recent.iter().enumerate() {
            if json {
                out.write_all(separator)?;
                separator = b",";
                serde_json::to_writer(&mut *out, line).map_err(io::Error::from)?;
            } else if plain {
                writeln!(out, "lines.{index}\t{line}")?;
            } else {
                writeln!(out, "{line}")?;
            }
        }
        if json {
            out.write_all(b"]}\n")
        } else if plain {
            if recent.is_empty() {
                writeln!(out, "lines\t[]")?;
            }
            writeln!(out, "schema\tclams.logs-show.v1")
        } else if recent.is_empty() {
            writeln!(
                out,
                "No log lines in {} match.",
                logging::directory().display()
            )
        } else {
            Ok(())
        }
    })?;
    let mut result = output(String::new(), json!({}))?;
    result.streamed = true;
    Ok(result)
}

fn export(args: &LogsExportArgs) -> CliResult<Output> {
    let now = SystemTime::now();
    let selection = Selection::new(&args.filter, now)?;
    let header = header(&selection, now);
    let to_stdout = args.output == Path::new("-");
    let line_count = if to_stdout {
        let mut stdout = io::stdout().lock();
        let count = write_export(&mut stdout, &header, &selection)?;
        stdout.flush()?;
        count
    } else {
        let mut file = BufWriter::new(create_new(&args.output)?);
        let written = write_export(&mut file, &header, &selection).and_then(|count| {
            file.into_inner()
                .map_err(io::IntoInnerError::into_error)?
                .sync_all()
                .map(|()| count)
        });
        match written {
            Ok(count) => count,
            Err(error) => {
                fs::remove_file(&args.output)?;
                return Err(format!(
                    "could not export the logs ({error}); the incomplete {} was removed",
                    args.output.display()
                )
                .into());
            }
        }
    };
    let destination = if to_stdout {
        "-".to_owned()
    } else {
        std::path::absolute(&args.output)?.display().to_string()
    };
    let mut result = record_output(
        format!("Exported {line_count} log lines to {destination}"),
        json!({
            "schema": "clams.logs-export.v1",
            "destination": destination,
            "line_count": line_count,
        }),
    )?;
    result.status_on_stderr = to_stdout;
    Ok(result)
}

#[doc = r" Writes the header, then each selected line as it is read; returns the line count."]
fn write_export(out: &mut dyn Write, header: &str, selection: &Selection) -> io::Result<usize> {
    out.write_all(header.as_bytes())?;
    selection.visit(|line| {
        out.write_all(line.as_bytes())?;
        out.write_all(b"\n")
    })
}

#[doc = r" Creates `path`, which must not exist, owner-only."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" A path that exists or cannot be created is a usage error naming the path."]
fn create_new(path: &Path) -> CliResult<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let file = options.open(path).map_err(|error| {
        format!(
            "could not create {}: {error}; choose a new file name",
            path.display()
        )
    })?;
    Ok(file)
}

fn header(selection: &Selection, now: SystemTime) -> String {
    let window = selection.cutoff.as_deref().map_or_else(
        || "all retained lines".to_owned(),
        |cutoff| format!("lines since {cutoff}"),
    );
    let level = selection.level.map_or("all levels", LogLevel::as_str);
    format!(
        "# Clams log export\n# version: {}\n# platform: {} {}\n# exported: {}\n# selection: {window}, {level}\n# Private values were masked when each line was logged and appear as kind:tag.\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        DateTime::<Utc>::from(now).format(TIMESTAMP),
    )
}

#[doc = r" The timestamp layout of each log line; fixed width, so text order is time order."]
const TIMESTAMP: &str = "%Y-%m-%dT%H:%M:%S%.3fZ";

#[doc = r" Which retained lines `--since` and `--level` select, from the files listed when it was made."]
struct Selection {
    #[doc = r" The oldest timestamp selected; `None` selects every retained line, including when the age"]
    #[doc = r" reaches before the earliest representable date."]
    cutoff: Option<String>,
    level: Option<LogLevel>,
    #[doc = r" The daily files written at or after the cutoff, oldest first, listed before any export file"]
    #[doc = r" is created so an export never reads its own output."]
    files: Vec<(PathBuf, u64)>,
}

impl Selection {
    fn new(filter: &LogsFilterArgs, now: SystemTime) -> io::Result<Self> {
        let cutoff = filter
            .since
            .and_then(|age| DateTime::<Utc>::from(now).checked_sub_signed(age.delta()));
        let since = cutoff.map(SystemTime::from);
        let files = logging::list(&logging::directory())?
            .into_iter()
            .filter(|file| since.is_none_or(|since| file.modified >= since))
            .map(|file| (file.path, file.len))
            .collect();
        Ok(Self {
            cutoff: cutoff.map(|cutoff| cutoff.format(TIMESTAMP).to_string()),
            level: filter.level,
            files,
        })
    }

    fn selects(&self, line: &str) -> bool {
        let recent = self
            .cutoff
            .as_deref()
            .is_none_or(|cutoff| line.get(..cutoff.len()).is_none_or(|time| time >= cutoff));
        recent
            && self
                .level
                .is_none_or(|minimum| level_of(line).is_none_or(|level| level >= minimum))
    }

    #[doc = r" Reads the listed files one line at a time, each only up to its size when listed, and passes each selected line to `visit`;"]
    #[doc = r" returns how many were selected."]
    fn visit(&self, mut visit: impl FnMut(&str) -> io::Result<()>) -> io::Result<usize> {
        let mut count: usize = 0;
        for (path, len) in &self.files {
            for line in BufReader::new(File::open(path)?.take(*len)).lines() {
                let line = line?;
                if self.selects(&line) {
                    visit(&line)?;
                    count = count
                        .checked_add(1)
                        .ok_or_else(|| io::Error::other("too many log lines to count"))?;
                }
            }
        }
        Ok(count)
    }
}

fn level_of(line: &str) -> Option<LogLevel> {
    LogLevel::from_line(line.split_whitespace().nth(1)?)
}

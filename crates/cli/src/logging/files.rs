#![doc = r" The log directory, daily log file names, appending to today's file and retention."]

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt as _;

use chrono::NaiveDate;

#[doc = r" Daily files kept; when a command starts, older files beyond this many are deleted."]
pub(crate) const RETAINED_FILES: usize = 14;

const PREFIX: &str = "clams-";
const SUFFIX: &str = ".log";

#[doc = r" The machine's log directory: `$HOME/.clams/logs`."]
pub(crate) fn directory() -> PathBuf {
    crate::args::clams_home().join("logs")
}

#[doc = r" The masking key file, kept outside the log directory so a shared copy of it never"]
#[doc = r" includes the key."]
pub(super) fn key_path() -> PathBuf {
    crate::args::clams_home().join("log.key")
}

fn file_name(day: NaiveDate) -> String {
    format!("{PREFIX}{}{SUFFIX}", day.format("%Y-%m-%d"))
}

#[doc = r" The day of a daily file name, `None` for a name outside the `clams-*.log` pattern."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns `InvalidData` for a `clams-*.log` name whose middle is not a date."]
fn day_of(name: &str) -> io::Result<Option<NaiveDate>> {
    let Some(date) = name
        .strip_prefix(PREFIX)
        .and_then(|rest| rest.strip_suffix(SUFFIX))
    else {
        return Ok(None);
    };
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(Some)
        .map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{name} in the log directory is not a daily log file ({error}); move or delete it"),
            )
        })
}

#[doc = r" One daily log file."]
pub(crate) struct DailyFile {
    pub(crate) day: NaiveDate,
    pub(crate) path: PathBuf,
    #[doc = r" When the file was last written, which bounds the newest line it holds."]
    pub(crate) modified: SystemTime,
    #[doc = r" The file's size when it was listed; a reader stops there, so output written to a log"]
    #[doc = r" file during the read is never read back."]
    pub(crate) len: u64,
}

#[doc = r" Lists the daily log files in `directory`, oldest first; a missing directory has none. Only"]
#[doc = r" regular files count: a symbolic link named like a log is ignored, so nothing outside the"]
#[doc = r" directory is ever read, exported or deleted."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the I/O error of reading the directory."]
pub(crate) fn list(directory: &Path) -> io::Result<Vec<DailyFile>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let day = match name.to_str() {
            Some(name) => day_of(name)?,
            None => None,
        };
        let Some(day) = day else {
            continue;
        };
        let path = entry.path();
        let metadata = entry.metadata()?;
        if metadata.file_type().is_file() {
            #[cfg(windows)]
            let metadata = File::open(&path)?.metadata()?;
            files.push(DailyFile {
                day,
                path,
                modified: metadata.modified()?,
                len: metadata.len(),
            });
        }
    }
    files.sort_by_key(|file| file.day);
    Ok(files)
}

#[doc = r" Deletes the oldest daily files beyond [`RETAINED_FILES`] and returns how many it deleted."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the first I/O error of listing or deleting; files after it are kept."]
pub(super) fn prune(directory: &Path) -> io::Result<usize> {
    let files = list(directory)?;
    let excess = files.len().saturating_sub(RETAINED_FILES);
    for file in files.iter().take(excess) {
        fs::remove_file(&file.path)?;
    }
    Ok(excess)
}

#[doc = r" Opens the file for `day` for appending, creating the directory and file owner-only. A"]
#[doc = r" symbolic link or other non-regular file at that name is refused, never written through."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the I/O error of creating the directory or opening the file."]
pub(super) fn open(directory: &Path, day: NaiveDate) -> io::Result<File> {
    create_private_dir(directory)?;
    let mut options = OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    options.mode(0o600);
    let path = directory.join(file_name(day));
    match fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.file_type().is_file() => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{} is not a regular file; move or delete it so a new log file is created",
                path.display()
            ),
        )),
        Ok(_) => options.open(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => options.open(path),
        Err(error) => Err(error),
    }
}

#[doc = r" The open daily file a command appends to. Each line goes to the file of its own UTC date, so"]
#[doc = r" a command that runs across midnight moves to the next day's file and every file holds one"]
#[doc = r" day's lines in time order."]
pub(super) struct DailyLog {
    directory: PathBuf,
    day: NaiveDate,
    file: File,
}

impl DailyLog {
    #[doc = r" Opens the file for `day` in `directory`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the error of [`open`]."]
    pub(super) fn open(directory: PathBuf, day: NaiveDate) -> io::Result<Self> {
        let file = open(&directory, day)?;
        Ok(Self {
            directory,
            day,
            file,
        })
    }

    #[doc = r" Appends `line` to the file of `day`, opening it first when the date has changed."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the error of opening the new day's file or of writing the line."]
    pub(super) fn append(&mut self, day: NaiveDate, line: &str) -> io::Result<()> {
        if day != self.day {
            self.file = open(&self.directory, day)?;
            self.day = day;
        }
        self.file.write_all(line.as_bytes())
    }
}

#[doc = r" Creates `directory` and any missing parents owner-only (0700 on Unix), so no other user can"]
#[doc = r" replace or delete the key or a log in them. Existing directories are left as they are."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns the I/O error of creating a directory."]
pub(super) fn create_private_dir(directory: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(directory)
}

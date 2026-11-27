#![doc = "Writes a report's files into its output directory, each by atomic replacement, after confirming any file it replaces."]

use std::fs;
use std::io;
use std::path::Path;

use crate::args::removal::ConfirmArgs;
use crate::failure::context;
use crate::storage::CliResult;
use crate::write_status::WriteStatus;

#[doc = r" One file to write: a validated name, its media type and its bytes."]
pub(super) struct Planned {
    pub(super) name: String,
    pub(super) media_type: &'static str,
    pub(super) bytes: Vec<u8>,
}

#[doc = r" One file written, or that a dry run would write."]
pub(super) struct Written {
    pub(super) name: String,
    pub(super) media_type: &'static str,
    pub(super) bytes: usize,
    pub(super) replaced: bool,
}

fn replace(directory: &Path, file: &Planned) -> io::Result<()> {
    let partial = directory.join(format!(
        ".{}.{}.partial",
        file.name,
        clams_ledger::Uuid::new_v4()
    ));
    let Err(failure) = fs::write(&partial, &file.bytes)
        .and_then(|()| fs::rename(&partial, directory.join(&file.name)))
    else {
        return Ok(());
    };
    match fs::remove_file(&partial) {
        Ok(()) => Err(failure),
        Err(cleanup) if cleanup.kind() == io::ErrorKind::NotFound => Err(failure),
        Err(cleanup) => Err(io::Error::new(
            failure.kind(),
            format!(
                "{failure}; the partial file {} was left behind and could not be removed: {cleanup}",
                partial.display()
            ),
        )),
    }
}

#[doc = r" Writes `files` into `directory`, creating it when missing. Replacing an existing file needs"]
#[doc = r" `confirm`; a dry run writes nothing."]
pub(super) fn write(
    directory: &Path,
    files: &[Planned],
    confirm: ConfirmArgs,
) -> CliResult<(WriteStatus, Vec<Written>)> {
    let mut written = Vec::with_capacity(files.len());
    for file in files {
        written.push(Written {
            name: file.name.clone(),
            media_type: file.media_type,
            bytes: file.bytes.len(),
            replaced: directory.join(&file.name).try_exists()?,
        });
    }
    let replaced: Vec<&str> = written
        .iter()
        .filter(|file| file.replaced)
        .map(|file| file.name.as_str())
        .collect();
    if !replaced.is_empty() {
        crate::presentation::confirm_removal(
            confirm.into(),
            &format!(
                "replacing {} in {}",
                replaced.join(", "),
                directory.display()
            ),
        )?;
    }
    if confirm.dry_run {
        return Ok((WriteStatus::DryRun { would_change: true }, written));
    }
    fs::create_dir_all(directory).map_err(context(format!(
        "could not create the output directory {}",
        directory.display()
    )))?;
    for file in files {
        replace(directory, file).map_err(context(format!(
            "could not write {} into {}",
            file.name,
            directory.display()
        )))?;
    }
    Ok((WriteStatus::Applied, written))
}

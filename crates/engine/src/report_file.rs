#![doc = "Report files: byte-bounded CSV record encoding, and the atomic publication of a report CSV or PDF file beside a preserved previous file."]

use std::{
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
};

use uuid::Uuid;

use crate::{EngineRead, ProjectionError, projection::file_publish, seams::DurableFs};

#[doc = "An explicit report file destination and its output bound."]
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ReportFileRequest {
    #[doc = "Report file destination outside the active book."]
    pub destination: PathBuf,
    #[doc = "Unique staging and preserved-file identity for this publication."]
    pub operation_id: Uuid,
    #[doc = "Maximum report file bytes."]
    pub max_file_bytes: u64,
}

impl ReportFileRequest {
    #[doc = "Creates a report file publication request."]
    #[must_use]
    pub const fn new(destination: PathBuf, operation_id: Uuid, max_file_bytes: u64) -> Self {
        Self {
            destination,
            operation_id,
            max_file_bytes,
        }
    }
}

#[doc = "Where a report file was published and what it replaced."]
#[non_exhaustive]
#[derive(Debug)]
pub struct ReportFilePublication {
    #[doc = "Published report file path."]
    pub destination: PathBuf,
    #[doc = "Preserved previous destination, absent for a newly created file."]
    pub preserved_previous: Option<PathBuf>,
    #[doc = "Report file size."]
    pub file_bytes: u64,
}

#[doc = "Writes CRLF CSV records with exact field text; empty fields stay empty."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns the CSV encoding or output failure."]
pub fn write_csv_records<R, F>(output: &mut dyn Write, records: R) -> io::Result<()>
where
    R: IntoIterator<Item = Vec<F>>,
    F: AsRef<[u8]>,
{
    let mut csv = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(output);
    for record in records {
        csv.write_record(&record).map_err(io::Error::other)?;
    }
    csv.flush()
}

impl EngineRead<'_> {
    #[doc = "Stages a caller-encoded report file under its byte bound and publishes it by atomic replacement."]
    #[doc = "An existing destination is preserved through a same-directory hard link."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns destination, byte-limit, encoding, write or durable-publication failures."]
    #[doc = "Failures before rename leave the destination unchanged."]
    pub fn publish_report_file(
        &self,
        request: &ReportFileRequest,
        write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> Result<ReportFilePublication, ProjectionError> {
        let engine = self.engine();
        publish(engine.root_path(), &engine.seams.fs, request, write)
    }

    #[doc = "Resolves a report output directory to the path to write into, outside the active engine root."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns the resolution failure, or a refusal when the directory overlaps the active engine root."]
    pub fn report_output_directory(&self, destination: &Path) -> Result<PathBuf, ProjectionError> {
        validated_destination(self.engine().root_path(), destination)
    }
}

fn validated_destination(root: &Path, destination: &Path) -> Result<PathBuf, ProjectionError> {
    crate::paths::validate_output_destination(root, destination).map_err(|source| {
        ProjectionError::Io {
            action: "validate report file destination",
            path: destination.to_path_buf(),
            source,
        }
    })
}

#[doc = "Validates the destination, stages the bounded report file, and publishes it."]
pub(crate) fn publish(
    root: &Path,
    durable: &DurableFs,
    request: &ReportFileRequest,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<ReportFilePublication, ProjectionError> {
    let destination = validated_destination(root, &request.destination)?;
    let staging = file_publish::staging_path(&destination, request.operation_id)?;
    let mut file = file_publish::create_staging_file(&staging)?;
    let result = write_staged(&mut file, request.max_file_bytes, write).map_err(|source| {
        ProjectionError::Io {
            action: "write report staging file",
            path: staging.clone(),
            source,
        }
    });
    drop(file);
    let result = result.and_then(|file_bytes| {
        file_publish::publish_file(&staging, &destination, request.operation_id, durable)
            .map(|previous| (file_bytes, previous))
    });
    match result {
        Ok((file_bytes, preserved_previous)) => {
            tracing::info!(
                path = %destination.display(),
                file_bytes,
                replaced = preserved_previous.is_some(),
                "report file written"
            );
            Ok(ReportFilePublication {
                destination,
                preserved_previous,
                file_bytes,
            })
        }
        Err(error) => {
            file_publish::cleanup_failed_staging(&staging, &error).map_err(|source| {
                ProjectionError::Io {
                    action: "clean report staging file",
                    path: staging,
                    source,
                }
            })?;
            Err(error)
        }
    }
}

fn write_staged(
    file: &mut File,
    maximum: u64,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<u64> {
    let mut bounded = BoundedFile {
        file,
        maximum,
        written: 0,
    };
    write(&mut bounded)?;
    bounded.flush()?;
    let written = bounded.written;
    file.sync_all()?;
    Ok(written)
}

struct BoundedFile<'file> {
    file: &'file mut File,
    maximum: u64,
    written: u64,
}

impl Write for BoundedFile<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let length = u64::try_from(bytes.len()).map_err(io::Error::other)?;
        if length > self.maximum.saturating_sub(self.written) {
            return Err(io::Error::other(format!(
                "report file exceeds its {}-byte output limit; narrow the report selection",
                self.maximum
            )));
        }
        let count = self.file.write(bytes)?;
        self.written = self
            .written
            .checked_add(u64::try_from(count).map_err(io::Error::other)?)
            .ok_or_else(|| io::Error::other("report file byte count overflow"))?;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

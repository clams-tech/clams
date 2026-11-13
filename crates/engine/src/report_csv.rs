#![doc = "Byte-bounded report CSV encoding and its atomic publication beside a preserved previous file."]

use std::{
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
};

use clams_ledger::Uuid;

use crate::{EngineRead, ProjectionError, projection::csv_publish, seams::DurableFs};

#[doc = "An explicit report CSV destination and its output bound."]
#[derive(Clone, Debug)]
pub struct ReportCsvRequest {
    #[doc = "CSV destination outside the active book."]
    pub destination: PathBuf,
    #[doc = "Unique staging and preserved-file identity for this publication."]
    pub operation_id: Uuid,
    #[doc = "Maximum encoded CSV bytes, including its header."]
    pub max_csv_bytes: u64,
}

#[doc = "Where a report CSV was published and what it replaced."]
#[derive(Debug)]
pub struct ReportCsvPublication {
    #[doc = "Published CSV path."]
    pub destination: PathBuf,
    #[doc = "Preserved previous destination, absent for a newly created file."]
    pub preserved_previous: Option<PathBuf>,
    #[doc = "Encoded CSV file size."]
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
    #[doc = "Stages caller-encoded CSV under its byte bound and publishes it by atomic replacement."]
    #[doc = "An existing destination is preserved through a same-directory hard link."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Returns destination, byte-limit, encoding, write or durable-publication failures."]
    #[doc = "Failures before rename leave the destination unchanged."]
    pub fn publish_report_csv(
        &self,
        request: &ReportCsvRequest,
        write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> Result<ReportCsvPublication, ProjectionError> {
        let engine = self.engine();
        publish(engine.root_path(), &engine.seams.fs, request, write)
    }
}

#[doc = "Validates the destination, stages the bounded CSV, and publishes it."]
pub(crate) fn publish(
    root: &Path,
    durable: &DurableFs,
    request: &ReportCsvRequest,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<ReportCsvPublication, ProjectionError> {
    let destination = crate::paths::validate_output_destination(root, &request.destination)
        .map_err(|source| ProjectionError::Io {
            action: "validate CSV destination",
            path: request.destination.clone(),
            source,
        })?;
    let staging = csv_publish::csv_staging_path(&destination, request.operation_id)?;
    let mut file = csv_publish::create_staging_file(&staging)?;
    let result = write_staged(&mut file, request.max_csv_bytes, write).map_err(|source| {
        ProjectionError::Io {
            action: "write CSV staging file",
            path: staging.clone(),
            source,
        }
    });
    drop(file);
    let result = result.and_then(|file_bytes| {
        csv_publish::publish_csv(&staging, &destination, request.operation_id, durable)
            .map(|previous| (file_bytes, previous))
    });
    match result {
        Ok((file_bytes, preserved_previous)) => Ok(ReportCsvPublication {
            destination,
            preserved_previous,
            file_bytes,
        }),
        Err(error) => {
            csv_publish::cleanup_failed_staging(&staging, &error).map_err(|source| {
                ProjectionError::Io {
                    action: "clean CSV staging file",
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
                "CSV exceeds its {}-byte output limit; narrow the report selection",
                self.maximum
            )));
        }
        let count = self.file.write(bytes)?;
        self.written = self
            .written
            .checked_add(u64::try_from(count).map_err(io::Error::other)?)
            .ok_or_else(|| io::Error::other("CSV byte count overflow"))?;
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#![doc = "Publishes one report CSV to `--output FILE|-` and renders its receipt."]

use std::{
    io::{self, Write},
    path::Path,
};

use clams_engine::{
    EngineRead,
    report_csv::{ReportCsvPublication, ReportCsvRequest},
};
use serde_json::json;

use crate::storage::CliResult;

#[doc = "Writes the caller's CSV to `output`; `-` sends it to stdout and the receipt to stderr."]
pub(super) fn export(
    read: &EngineRead<'_>,
    output: &Path,
    schema: &str,
    json_output: bool,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> CliResult<String> {
    let target = crate::presentation::CsvTarget::prepare(output)?;
    let publication = read.publish_report_csv(
        &ReportCsvRequest {
            destination: target.path().to_path_buf(),
            operation_id: clams_ledger::Uuid::new_v4(),
            max_csv_bytes: crate::limits::MAX_CSV_OUTPUT_BYTES,
        },
        write,
    )?;
    let shown = target.commit()?;
    receipt(&publication, &shown, schema, json_output)
}

fn receipt(
    publication: &ReportCsvPublication,
    shown: &Path,
    schema: &str,
    json_output: bool,
) -> CliResult<String> {
    if json_output {
        return Ok(crate::presentation::format_json(&json!({
            "schema": schema,
            "destination": shown,
            "preserved_previous": publication.preserved_previous,
            "file_bytes": publication.file_bytes,
        }))?);
    }
    let previous = publication
        .preserved_previous
        .as_ref()
        .map_or_else(String::new, |path| {
            format!("; preserved previous output at {}", path.display())
        });
    Ok(format!(
        "Exported {} CSV bytes to {}{previous}",
        publication.file_bytes,
        shown.display()
    ))
}

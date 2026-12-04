#![doc = "Publishes one report CSV or PDF to `--output FILE|-` and renders its receipt."]

use std::{
    io::{self, IsTerminal as _, Write},
    path::Path,
};

use clams_engine::{
    EngineRead,
    report_file::{ReportFilePublication, ReportFileRequest},
};
use clams_reports::document::Section;
use serde_json::json;

use crate::{
    args::report::{PdfOutputArgs, ReportFormat, ReportOutputArgs},
    pdf::Paper,
    storage::CliResult,
};

#[doc = "A report file requested with `--output`, in its format."]
pub(super) enum Destination<'args> {
    #[doc = "CSV at a path or `-`."]
    Csv(&'args Path),
    #[doc = "PDF at a path or `-`, on a paper size."]
    Pdf { path: &'args Path, paper: Paper },
}

#[doc = "The requested report file, or `None` to display the report."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Refuses `--paper` combined with explicit `--format csv`."]
pub(super) fn destination(args: &ReportOutputArgs) -> CliResult<Option<Destination<'_>>> {
    let Some(path) = args.output.as_deref() else {
        return Ok(None);
    };
    let format = args
        .format
        .unwrap_or_else(|| inferred_format(path, args.paper));
    match (format, args.paper) {
        (ReportFormat::Csv, None) => Ok(Some(Destination::Csv(path))),
        (ReportFormat::Csv, Some(_)) => Err("--paper applies only to --format pdf".into()),
        (ReportFormat::Pdf, paper) => Ok(Some(Destination::Pdf {
            path,
            paper: paper.unwrap_or_default(),
        })),
    }
}

#[doc = "The requested PDF file for reports without CSV output, defaulting omitted `--format` to PDF."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Refuses an implicit `.csv` extension."]
pub(super) fn pdf_destination<'args>(
    args: &'args PdfOutputArgs,
    report: &str,
) -> CliResult<Option<(&'args Path, Paper)>> {
    let Some(path) = args.output.as_deref() else {
        return Ok(None);
    };
    if args.format.is_none() && has_extension(path, "csv") {
        return Err(format!(
            "{report} has no CSV output; write a PDF with a .pdf path or --format pdf"
        )
        .into());
    }
    Ok(Some((path, args.paper.unwrap_or_default())))
}

fn inferred_format(path: &Path, paper: Option<Paper>) -> ReportFormat {
    if paper.is_some() || has_extension(path, "pdf") {
        ReportFormat::Pdf
    } else {
        ReportFormat::Csv
    }
}

fn has_extension(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(expected))
}

#[doc = "Writes the caller's CSV to `output`; `-` sends it to stdout and the receipt to stderr."]
pub(super) fn csv(
    read: &EngineRead<'_>,
    output: &Path,
    schema: &str,
    json_output: bool,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> CliResult<String> {
    publish(read, output, schema, json_output, "CSV", write)
}

#[doc = "Validates `title` and `sections` as one document and writes it as a PDF on `paper` to `output`."]
#[doc = ""]
#[doc = "`-` sends the PDF to stdout and the receipt to stderr, and is refused when stdout is a terminal."]
pub(super) fn pdf(
    read: &EngineRead<'_>,
    output: &Path,
    paper: Paper,
    schema: &str,
    json_output: bool,
    title: &str,
    sections: Vec<Section>,
) -> CliResult<String> {
    if output == Path::new("-") && io::stdout().is_terminal() {
        return Err(
            "refusing to write a binary PDF to the terminal; redirect stdout to a file or pass --output FILE"
                .into(),
        );
    }
    let document = super::document::checked(title, sections, "use --format csv")?;
    let bytes = crate::pdf::render(&document, paper).map_err(crate::failure::context(
        "the report cannot be drawn as a PDF; rename the label or edit the note that holds the character, or use --format csv",
    ))?;
    publish(read, output, schema, json_output, "PDF", |writer| {
        writer.write_all(&bytes)
    })
}

fn publish(
    read: &EngineRead<'_>,
    output: &Path,
    schema: &str,
    json_output: bool,
    format: &str,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> CliResult<String> {
    let target = crate::presentation::OutputTarget::prepare(output)?;
    let publication = read.publish_report_file(
        &ReportFileRequest::new(
            target.path().to_path_buf(),
            uuid::Uuid::new_v4(),
            crate::limits::MAX_REPORT_FILE_BYTES,
        ),
        write,
    )?;
    let shown = target.commit()?;
    receipt(&publication, &shown, schema, json_output, format)
}

fn receipt(
    publication: &ReportFilePublication,
    shown: &Path,
    schema: &str,
    json_output: bool,
    format: &str,
) -> CliResult<String> {
    if json_output {
        return Ok(crate::presentation::format_json(&json!({
            "schema": schema,
            "destination": shown,
            "preserved_previous": publication.preserved_previous,
            "file_bytes": publication.file_bytes,
        }))?);
    }
    if crate::presentation::plain() {
        return Ok(crate::presentation::plain_record(&json!({
            "schema": schema,
            "destination": shown,
            "preserved_previous": publication.preserved_previous,
            "file_bytes": publication.file_bytes,
        })));
    }
    Ok(format!(
        "Exported {} {format} bytes to {}{}",
        publication.file_bytes,
        shown.display(),
        preserved_text(publication.preserved_previous.as_deref())
    ))
}

#[doc = "The receipt suffix naming where the replaced file was preserved, or nothing."]
pub(super) fn preserved_text(previous: Option<&Path>) -> String {
    previous.map_or_else(String::new, |path| {
        format!("; preserved previous output at {}", path.display())
    })
}

#![doc = "The `--output`, `--format` and `--paper` flags that write a report to a CSV or PDF file."]

use std::path::PathBuf;

use clap::{Args, ValueEnum};

use crate::pdf::Paper;

#[doc = "The file format a report writes to `--output`."]
#[derive(Clone, Copy, Default, ValueEnum)]
pub(crate) enum ReportFormat {
    #[doc = "Comma-separated values with exact amounts."]
    #[default]
    Csv,
    #[doc = "A printable PDF of the report's tables."]
    Pdf,
}

#[doc = "The file format a PDF-only report writes to `--output`."]
#[derive(Clone, Copy, Default, ValueEnum)]
pub(crate) enum PdfFormat {
    #[doc = "A printable PDF of the report's tables."]
    #[default]
    Pdf,
}

#[doc = "Where and how a report is written to a file instead of displayed."]
#[derive(Args)]
pub(crate) struct ReportOutputArgs {
    #[doc = "Write the report to FILE, or - for stdout with the receipt on stderr."]
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,
    #[doc = "File format of --output; inferred from .pdf or --paper, else csv."]
    #[arg(long, value_enum, value_name = "FORMAT", requires = "output")]
    pub format: Option<ReportFormat>,
    #[doc = "PDF page size [default: a4]; implies --format pdf."]
    #[arg(long, value_enum, value_name = "SIZE", requires = "output")]
    pub paper: Option<Paper>,
}

#[doc = "Where and how a PDF-only report is written to a file instead of displayed."]
#[derive(Args)]
pub(crate) struct PdfOutputArgs {
    #[doc = "Write the PDF report to FILE, or - for stdout with the receipt on stderr."]
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,
    #[doc = "File format of --output [default: pdf]."]
    #[arg(long, value_enum, value_name = "FORMAT", requires = "output")]
    pub format: Option<PdfFormat>,
    #[doc = "PDF page size [default: a4]; implies --format pdf."]
    #[arg(long, value_enum, value_name = "SIZE", requires = "output")]
    pub paper: Option<Paper>,
}

#![doc = "Discovery, pre-validation, preview and import of a directory of mapped CSV files."]

use std::{
    ffi::OsStr,
    fmt::Write as _,
    fs::{self, DirEntry},
    path::{Path, PathBuf},
};

use clams_engine::{Engine, StatementEventCorrection, StatementImportReceipt};
use serde_json::{Value, json};

use super::mapped::{self, Target};
use crate::{
    connection::statement,
    storage::{CliResult, Output, record_output},
};

const DIRECTORY_SCHEMA: &str = "clams.connection-import-directory.v1";
const DIRECTORY_PREVIEW_SCHEMA: &str = "clams.connection-import-directory-preview.v1";

struct ImportedFile {
    name: String,
    path: PathBuf,
    receipt: StatementImportReceipt,
}

#[doc = "Whether `path` names an existing directory (`-` is stdin and never a directory)."]
pub(super) fn is_directory(path: &Path) -> CliResult<bool> {
    if path == Path::new("-") {
        return Ok(false);
    }
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(crate::failure::context(format!(
            "cannot inspect import path {}",
            path.display()
        ))(error)),
    }
}

#[doc = "Top-level non-hidden `.csv` files in `directory`, sorted deterministically by filename."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Fails when `directory` cannot be read, a `.csv` symlink cannot be resolved, or no `.csv` files exist."]
pub(super) fn csv_files(directory: &Path) -> CliResult<Vec<PathBuf>> {
    let entries = fs::read_dir(directory).map_err(crate::failure::context(format!(
        "cannot read directory {}",
        directory.display()
    )))?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(crate::failure::context(format!(
            "cannot read directory entry in {}",
            directory.display()
        )))?;
        let path = entry.path();
        if !has_csv_filename(&path) {
            continue;
        }
        if is_importable_file(&entry, &path)? {
            files.push(path);
        }
    }
    if files.is_empty() {
        return Err(format!("no .csv files found in {}", directory.display()).into());
    }
    files.sort_by(|left, right| left.file_name().cmp(&right.file_name()));
    Ok(files)
}

#[doc = "Previews or imports every top-level `.csv` file in `directory` using `target`."]
#[doc = ""]
#[doc = "Every file is validated read-only before any file is written, so a rejected file leaves the book unchanged."]
pub(super) fn import(
    engine: &mut Engine,
    target: &Target,
    directory: &Path,
    imported_at_millis: i64,
    corrections: &[StatementEventCorrection],
    dry_run: bool,
) -> CliResult<Output> {
    if matches!(target, Target::Lightning { .. }) {
        return Err("a directory import is not supported for mapped Lightning records because each file replaces all mapped Lightning records on the connection; combine them into one file".into());
    }
    if !corrections.is_empty() {
        return Err(
            "--correction applies to a single file; pass the specific CSV file to apply a correction"
                .into(),
        );
    }
    let files = csv_files(directory)?;
    if dry_run {
        return preview_directory(engine, target, directory, &files, imported_at_millis);
    }
    for path in &files {
        let _validated = preview_file(engine, target, path, imported_at_millis)?;
    }
    let mut family = "Custom";
    let mut source = "custom-csv";
    let mut imported = Vec::with_capacity(files.len());
    for path in files {
        let original = read_file(&path)?;
        let (file_family, file_source, receipt) =
            mapped::import_statement(engine, target, original, imported_at_millis, &[]).map_err(
                crate::failure::context(format!("cannot import {}", path.display())),
            )?;
        family = file_family;
        source = file_source;
        tracing::info!(
            target: "clams::import",
            family = file_family,
            source = file_source,
            file = %file_label(&path),
            imported = receipt.imported,
            event_count = receipt.event_ids.len(),
            review_count = receipt.review_rows,
            "statement file imported"
        );
        imported.push(ImportedFile {
            name: file_label(&path),
            path,
            receipt,
        });
    }
    render_import(directory, family, source, imported_at_millis, &imported)
}

fn preview_directory(
    engine: &Engine,
    target: &Target,
    directory: &Path,
    files: &[PathBuf],
    imported_at_millis: i64,
) -> CliResult<Output> {
    let mut table_rows = Vec::new();
    let mut json_files = Vec::with_capacity(files.len());
    let mut reviews_total: usize = 0;
    for path in files {
        let mut value = preview_file(engine, target, path, imported_at_millis)?;
        let name = file_label(path);
        let rows = mapped::preview_rows(&value);
        reviews_total = reviews_total.saturating_add(mapped::count_reviews(&rows));
        for mut cells in rows {
            cells.insert(0, name.clone());
            table_rows.push(cells);
        }
        if let Some(object) = value.as_object_mut() {
            object.insert("file".to_owned(), Value::from(name));
            object.insert("path".to_owned(), Value::from(path.display().to_string()));
        }
        json_files.push(value);
    }
    let message = format!(
        "{}\n\nPreview of {} rows across {} files, {reviews_total} needing review; nothing was imported. --json lists every mapped fact.",
        crate::table::listing(
            &["FILE", "ROW", "RESULT", "DETAIL"],
            &table_rows,
            "The files have no data rows."
        ),
        table_rows.len(),
        files.len(),
    );
    record_output(
        message,
        json!({
            "schema": DIRECTORY_PREVIEW_SCHEMA,
            "directory": directory.display().to_string(),
            "files_total": files.len(),
            "rows_total": table_rows.len(),
            "review_rows": reviews_total,
            "files": json_files,
        }),
    )
}

fn render_import(
    directory: &Path,
    family: &str,
    source: &str,
    imported_at_millis: i64,
    files: &[ImportedFile],
) -> CliResult<Output> {
    let coverage = statement::history_coverage(source);
    let mut files_imported: usize = 0;
    let mut files_unchanged: usize = 0;
    let mut event_count: usize = 0;
    let mut review_rows: usize = 0;
    let mut table_rows = Vec::with_capacity(files.len());
    let mut json_files = Vec::with_capacity(files.len());
    for file in files {
        let receipt = &file.receipt;
        let status = if receipt.imported {
            files_imported = files_imported.saturating_add(1);
            "imported"
        } else {
            files_unchanged = files_unchanged.saturating_add(1);
            "unchanged"
        };
        event_count = event_count.saturating_add(receipt.event_ids.len());
        review_rows = review_rows.saturating_add(receipt.review_rows);
        let outcomes = if receipt.outcomes.is_empty() {
            "-".to_owned()
        } else {
            statement::outcome_counts(&receipt.outcomes)
        };
        table_rows.push(vec![
            file.name.clone(),
            status.to_owned(),
            receipt.event_ids.len().to_string(),
            receipt.review_rows.to_string(),
            outcomes,
        ]);
        json_files.push(json!({
            "file": file.name,
            "path": file.path.display().to_string(),
            "archive_id": receipt.archive_id,
            "imported": receipt.imported,
            "revision": receipt.revision,
            "event_ids": receipt.event_ids,
            "review_rows": receipt.review_rows,
            "outcomes": receipt.outcomes,
        }));
    }
    let any_imported = files_imported > 0;
    let next = any_imported.then_some("clams journals process");
    let mut message = crate::table::listing(
        &["FILE", "STATUS", "EVENTS", "REVIEWS", "OUTCOMES"],
        &table_rows,
        "No files imported.",
    );
    if any_imported {
        write!(
            message,
            "\n\nImported {files_imported} of {} {family} files ({files_unchanged} unchanged), {event_count} events with {review_rows} review rows; history coverage is {coverage}\n--json lists each file's archive_id and each event's current revision",
            files.len()
        )?;
    } else {
        write!(
            message,
            "\n\nAll {} {family} files were already imported; nothing changed",
            files.len()
        )?;
    }
    if let Some(command) = next {
        write!(message, "\nNext: {command}")?;
    }
    record_output(
        message,
        json!({
            "schema": DIRECTORY_SCHEMA,
            "source": source,
            "history_coverage": coverage,
            "directory": directory.display().to_string(),
            "imported": any_imported,
            "files_total": files.len(),
            "files_imported": files_imported,
            "files_unchanged": files_unchanged,
            "event_count": event_count,
            "review_rows": review_rows,
            "imported_at_millis": imported_at_millis,
            "next_command": next,
            "files": json_files,
        }),
    )
}

fn preview_file(
    engine: &Engine,
    target: &Target,
    path: &Path,
    imported_at_millis: i64,
) -> CliResult<Value> {
    let original = read_file(path)?;
    mapped::preview_value(engine, target, original, imported_at_millis, &[]).map_err(
        crate::failure::context(format!("cannot import {}", path.display())),
    )
}

fn read_file(path: &Path) -> CliResult<Vec<u8>> {
    statement::read_bounded(path).map_err(crate::failure::context(format!(
        "cannot read {}",
        path.display()
    )))
}

fn has_csv_filename(path: &Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    if name.as_encoded_bytes().starts_with(b".") {
        return false;
    }
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"))
}

fn is_importable_file(entry: &DirEntry, path: &Path) -> CliResult<bool> {
    let file_type = entry.file_type().map_err(crate::failure::context(format!(
        "cannot inspect {}",
        path.display()
    )))?;
    if file_type.is_file() {
        return Ok(true);
    }
    if file_type.is_symlink() {
        let metadata = fs::metadata(path).map_err(crate::failure::context(format!(
            "cannot follow symlink {}",
            path.display()
        )))?;
        return Ok(metadata.is_file());
    }
    Ok(false)
}

fn file_label(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

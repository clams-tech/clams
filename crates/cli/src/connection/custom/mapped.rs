#![doc = "Dispatches a mapped CSV to its accounting owner and presents the prepared facts."]

mod resolve;

pub(super) use resolve::target as resolve_target;

use crate::args::removal::ConfirmArgs;
use crate::storage::{CliResult, Output, record_output};
use clams_core::custom::CustomStatementContext;
use clams_core::phoenix::PhoenixStatementContext;
use clams_core::river::RiverStatementContext;
use clams_engine::{
    Engine, StandardCustomImportRequest, StandardPhoenixImportRequest, StandardRiverImportRequest,
    StatementEventCorrection, StatementImportReceipt,
};
use clams_ledger::{ConnectionId, OnchainSourceId};
use clams_source::csv_mapping::CsvMapping;

#[doc = "Validated connection, mapping and chain context shared across one or more mapped files."]
pub(super) enum Target {
    Custom {
        context: CustomStatementContext,
        mapping_json: String,
    },
    River {
        context: RiverStatementContext,
        mapping: CsvMapping,
    },
    Phoenix {
        context: PhoenixStatementContext,
        mapping: CsvMapping,
    },
    Lightning {
        connection_id: ConnectionId,
        network: bitcoin::Network,
        mapping: CsvMapping,
    },
    Onchain {
        connection_id: ConnectionId,
        network: bitcoin::Network,
        mapping: CsvMapping,
        hydrate: Option<OnchainSourceId>,
    },
    Liquid {
        connection_id: ConnectionId,
        genesis: String,
        mapping: CsvMapping,
        hydrate: Option<OnchainSourceId>,
    },
}

#[doc = "Previews one mapped file without writing to the book and returns its raw preview JSON."]
pub(super) fn preview_value(
    engine: &Engine,
    target: &Target,
    original: Vec<u8>,
    imported_at_millis: i64,
    corrections: &[StatementEventCorrection],
) -> CliResult<serde_json::Value> {
    match target {
        Target::Custom {
            context,
            mapping_json,
        } => {
            let request = StandardCustomImportRequest {
                imported_at_millis,
                original,
                context: context.clone(),
                mapping_json: mapping_json.clone(),
                corrections: corrections.to_vec(),
            };
            Ok(serde_json::to_value(
                engine
                    .preview_standard_custom_statement(&request)
                    .map_err(|error| super::import_error(error, mapping_json))?,
            )?)
        }
        Target::River { context, mapping } => {
            let request = StandardRiverImportRequest {
                original,
                context: context.clone(),
                imported_at_millis,
                corrections: corrections.to_vec(),
            };
            Ok(serde_json::to_value(
                engine.preview_mapped_river_statement(&request, mapping)?,
            )?)
        }
        Target::Phoenix { context, mapping } => {
            let request = StandardPhoenixImportRequest {
                original,
                context: context.clone(),
                producer: clams_engine::PhoenixStatementProducer::Phoenix,
                imported_at_millis,
                corrections: corrections.to_vec(),
            };
            Ok(serde_json::to_value(
                engine.preview_mapped_phoenix_statement(&request, mapping)?,
            )?)
        }
        Target::Lightning {
            connection_id,
            network,
            mapping,
        } => {
            if !corrections.is_empty() {
                return Err(
                    "Lightning node records use their native source IDs; omit --correction".into(),
                );
            }
            let request = clams_engine::LightningCsvImportRequest {
                connection_id: *connection_id,
                network: *network,
                original: &original,
                mapping,
            };
            Ok(serde_json::to_value(
                engine.preview_lightning_csv(&request)?,
            )?)
        }
        Target::Onchain {
            connection_id,
            network,
            mapping,
            hydrate,
        } => {
            let request = clams_engine::OnchainCsvRequest {
                connection_id: *connection_id,
                network: *network,
                bytes: &original,
                now_millis: imported_at_millis,
                mapping,
                hydrate: *hydrate,
                corrections,
            };
            Ok(serde_json::to_value(engine.preview_onchain_csv(&request)?)?)
        }
        Target::Liquid {
            connection_id,
            genesis,
            mapping,
            hydrate,
        } => {
            let request = clams_engine::LiquidCsvRequest {
                connection_id: *connection_id,
                network: genesis.parse()?,
                mapping,
                bytes: &original,
                now_millis: imported_at_millis,
                hydrate: *hydrate,
                corrections,
            };
            Ok(serde_json::to_value(engine.preview_liquid_csv(&request)?)?)
        }
    }
}

#[doc = "Imports one statement-backed mapped file and returns its family, source name and receipt."]
pub(super) fn import_statement(
    engine: &mut Engine,
    target: &Target,
    original: Vec<u8>,
    imported_at_millis: i64,
    corrections: &[StatementEventCorrection],
) -> CliResult<(&'static str, &'static str, StatementImportReceipt)> {
    match target {
        Target::Custom {
            context,
            mapping_json,
        } => {
            let request = StandardCustomImportRequest {
                imported_at_millis,
                original,
                context: context.clone(),
                mapping_json: mapping_json.clone(),
                corrections: corrections.to_vec(),
            };
            let receipt = engine
                .import_standard_custom_statement(&request)
                .map_err(|error| super::import_error(error, mapping_json))?;
            Ok(("Custom", "custom-csv", receipt))
        }
        Target::River { context, mapping } => {
            let request = StandardRiverImportRequest {
                original,
                context: context.clone(),
                imported_at_millis,
                corrections: corrections.to_vec(),
            };
            let receipt = engine.import_mapped_river_statement(&request, mapping)?;
            Ok(("Custom", "mapped-river", receipt))
        }
        Target::Phoenix { context, mapping } => {
            let request = StandardPhoenixImportRequest {
                original,
                context: context.clone(),
                producer: clams_engine::PhoenixStatementProducer::Phoenix,
                imported_at_millis,
                corrections: corrections.to_vec(),
            };
            let receipt = engine.import_mapped_phoenix_statement(&request, mapping)?;
            Ok(("Custom", "mapped-phoenix", receipt))
        }
        Target::Onchain {
            connection_id,
            network,
            mapping,
            hydrate,
        } => {
            let request = clams_engine::OnchainCsvRequest {
                connection_id: *connection_id,
                network: *network,
                bytes: &original,
                now_millis: imported_at_millis,
                mapping,
                hydrate: *hydrate,
                corrections,
            };
            let receipt = engine.import_onchain_csv(&request)?;
            Ok(("Onchain", "mapped-onchain", receipt))
        }
        Target::Liquid {
            connection_id,
            genesis,
            mapping,
            hydrate,
        } => {
            let request = clams_engine::LiquidCsvRequest {
                connection_id: *connection_id,
                network: genesis.parse()?,
                mapping,
                bytes: &original,
                now_millis: imported_at_millis,
                hydrate: *hydrate,
                corrections,
            };
            let receipt = engine.import_liquid_csv(&request)?;
            Ok(("Liquid", "mapped-liquid", receipt))
        }
        Target::Lightning { .. } => {
            Err("a directory import is not supported for mapped Lightning records because each file replaces all mapped Lightning records on the connection; combine them into one file".into())
        }
    }
}

#[doc = "Presents a single-file preview as a row table, and under `--json` as the full preview with schema"]
#[doc = "`clams.connection-import-preview.v1`."]
pub(super) fn preview(mut value: serde_json::Value) -> CliResult<Output> {
    let rows = preview_rows(&value);
    let reviews = count_reviews(&rows);
    let message = format!(
        "{}\n\nPreview of {} rows, {reviews} needing review; nothing was imported. --json lists every mapped fact.",
        crate::table::listing(
            &["ROW", "RESULT", "DETAIL"],
            &rows,
            "The file has no data rows."
        ),
        rows.len()
    );
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "schema".to_owned(),
            serde_json::Value::from("clams.connection-import-preview.v1"),
        );
    }
    record_output(message, value)
}

pub(super) fn preview_rows(value: &serde_json::Value) -> Vec<Vec<String>> {
    value
        .get("rows")
        .and_then(serde_json::Value::as_array)
        .map(|rows| rows.iter().map(super::preview::row).collect())
        .unwrap_or_default()
}

pub(super) fn count_reviews(rows: &[Vec<String>]) -> usize {
    rows.iter()
        .filter(|row| row.get(1).is_some_and(|result| result == "review"))
        .count()
}

#[doc = "Imports a single mapped Lightning file, confirming replacement of existing mapped records."]
pub(super) fn lightning(
    engine: &mut Engine,
    connection_id: ConnectionId,
    network: bitcoin::Network,
    original: &[u8],
    mapping: &CsvMapping,
    corrections: &[StatementEventCorrection],
    confirm: ConfirmArgs,
) -> CliResult<Output> {
    if !corrections.is_empty() {
        return Err("Lightning node records use their native source IDs; omit --correction".into());
    }
    let request = clams_engine::LightningCsvImportRequest {
        connection_id,
        network,
        original,
        mapping,
    };
    if engine.read()?.has_lightning_csv_records(connection_id)? {
        crate::presentation::confirm_removal(
            confirm.into(),
            &format!("replacing existing mapped Lightning records on connection {connection_id}"),
        )?;
    }
    let receipt = engine.import_lightning_csv(&request)?;
    let next = receipt.changed.then_some("clams journals process");
    let message = if receipt.changed {
        format!(
            "Imported {} Lightning records with {} review rows; the file replaces this connection's mapped Lightning records\nNext: clams journals process",
            receipt.records, receipt.reviews
        )
    } else {
        "This Lightning file matches the records already imported; nothing changed".to_owned()
    };
    record_output(
        message,
        serde_json::json!({
            "schema": "clams.connection-import.v1",
            "source": "mapped-lightning",
            "history_coverage": "complete",
            "imported": receipt.changed,
            "records": receipt.records,
            "review_rows": receipt.reviews,
            "next_command": next,
        }),
    )
}

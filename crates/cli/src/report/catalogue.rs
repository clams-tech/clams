#![doc = r" Balance-sheet asset and connection display metadata read from the catalogue entries a generation references."]

use clams_reports::{AssetMetadata, ConnectionMetadata};
use clams_storage_sqlite::api::journal::JournalReportMetadata;
use serde_json::{Value, json};

use crate::storage::CliResult;

#[doc = r" Code, unit and precision of every asset the generation references, from the catalogue."]
pub(super) fn assets(metadata: &JournalReportMetadata) -> CliResult<Vec<AssetMetadata>> {
    Ok(metadata
        .assets
        .iter()
        .map(|asset| AssetMetadata::try_new(asset.id, &asset.code, &asset.unit, asset.precision))
        .collect::<Result<Vec<_>, _>>()?)
}

#[doc = r" Labels of every connection the generation references, or none without a breakdown."]
pub(super) fn connections(
    metadata: &JournalReportMetadata,
    connection_breakdown: bool,
) -> CliResult<Vec<ConnectionMetadata>> {
    if !connection_breakdown {
        return Ok(Vec::new());
    }
    Ok(metadata
        .connections
        .iter()
        .map(|connection| {
            ConnectionMetadata::try_new_with_deleted(
                connection.id,
                &connection.label,
                connection.deleted,
            )
            .and_then(|metadata| metadata.with_network(connection.network.as_deref()))
        })
        .collect::<Result<Vec<_>, _>>()?)
}

#[doc = r" The `selection` object of `clams.balance-sheet.v1`: the persisted chart and catalogue assets."]
pub(super) fn selection_json(assets: &[AssetMetadata]) -> Value {
    json!({
        "chart": "persisted-catalogue",
        "assets": assets.iter().map(|asset| json!({
            "asset_id": asset.id().to_string(),
            "code": asset.code(),
            "unit": asset.unit(),
            "precision": asset.precision(),
        })).collect::<Vec<_>>(),
    })
}

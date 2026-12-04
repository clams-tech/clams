#![doc = r" Balance-report asset, connection and instrument display metadata read from the catalogue entries a generation references."]

use clams_engine::api::journal::JournalReportMetadata;
use clams_reports::{AssetMetadata, ConnectionMetadata, account_balances::AccountBalanceMetadata};
use serde_json::{Value, json};

use crate::{args::report::BalanceBy, storage::CliResult};

#[doc = r" Code, unit and precision of every asset the generation references, from the catalogue."]
pub(super) fn assets(metadata: &JournalReportMetadata) -> CliResult<Vec<AssetMetadata>> {
    Ok(metadata
        .assets
        .iter()
        .map(|asset| AssetMetadata::try_new(asset.id, &asset.code, &asset.unit, asset.precision))
        .collect::<Result<Vec<_>, _>>()?)
}

#[doc = r" Asset, connection and instrument display metadata for a balance report broken down `by`."]
#[doc = r" Without a breakdown the report needs no connection or instrument labels."]
pub(super) fn balance_metadata(
    metadata: &JournalReportMetadata,
    assets: &[AssetMetadata],
    by: Option<BalanceBy>,
) -> CliResult<AccountBalanceMetadata> {
    if by.is_none() {
        return Ok(AccountBalanceMetadata::try_new(
            assets.to_vec(),
            Vec::new(),
        )?);
    }
    let connections = metadata
        .connections
        .iter()
        .map(|connection| {
            ConnectionMetadata::try_new_with_deleted(
                connection.id,
                &connection.label,
                connection.lifecycle == clams_engine::api::RecordLifecycle::Deleted,
            )
            .and_then(|metadata| metadata.with_network(connection.network.as_deref()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(
        AccountBalanceMetadata::try_new(assets.to_vec(), connections)?
            .with_instrument_labels(metadata.instrument_labels.clone()),
    )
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

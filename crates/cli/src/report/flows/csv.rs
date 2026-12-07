#![doc = "CSV row export for directed fund-flows reports."]

use clams_engine::flows::FlowsReceipt;
use clams_reports::AssetMetadata;

use super::FlowLabels;

pub(super) fn records(receipt: &FlowsReceipt, labels: &FlowLabels) -> Vec<Vec<String>> {
    let mut rows = vec![vec![
        "network".to_owned(),
        "category".to_owned(),
        "account_key".to_owned(),
        "account_label".to_owned(),
        "from_connection".to_owned(),
        "to_connection".to_owned(),
        "mechanism".to_owned(),
        "asset_code".to_owned(),
        "unit".to_owned(),
        "amount".to_owned(),
        "count".to_owned(),
    ]];
    for net in &receipt.networks {
        for row in &net.report.external_inflows {
            let asset = labels.asset(row.asset_id);
            rows.push(vec![
                net.network.clone(),
                "external_inflow".to_owned(),
                labels.account_key(row.account_id).unwrap_or("").to_owned(),
                labels.account_label(row.account_id),
                String::new(),
                labels.connection_label(row.connection_id),
                String::new(),
                asset.map_or("", AssetMetadata::code).to_owned(),
                asset.map_or("", AssetMetadata::unit).to_owned(),
                row.amount.to_string(),
                String::new(),
            ]);
        }
        for row in &net.report.internal_transfers {
            let asset = labels.asset(row.asset_id);
            rows.push(vec![
                net.network.clone(),
                "internal_transfer".to_owned(),
                String::new(),
                String::new(),
                labels.connection_label(row.from_connection_id),
                labels.connection_label(row.to_connection_id),
                row.mechanism.as_str().to_owned(),
                asset.map_or("", AssetMetadata::code).to_owned(),
                asset.map_or("", AssetMetadata::unit).to_owned(),
                row.amount.to_string(),
                row.count.to_string(),
            ]);
        }
        for row in &net.report.external_outflows {
            let asset = labels.asset(row.asset_id);
            rows.push(vec![
                net.network.clone(),
                "external_outflow".to_owned(),
                labels.account_key(row.account_id).unwrap_or("").to_owned(),
                labels.account_label(row.account_id),
                labels.connection_label(row.connection_id),
                String::new(),
                String::new(),
                asset.map_or("", AssetMetadata::code).to_owned(),
                asset.map_or("", AssetMetadata::unit).to_owned(),
                row.amount.to_string(),
                String::new(),
            ]);
        }
        for row in &net.report.unmatched_clearing {
            let asset = labels.asset(row.asset_id);
            rows.push(vec![
                net.network.clone(),
                "unmatched_clearing".to_owned(),
                String::new(),
                String::new(),
                labels.connection_label(row.connection_id),
                String::new(),
                row.mechanism.as_str().to_owned(),
                asset.map_or("", AssetMetadata::code).to_owned(),
                asset.map_or("", AssetMetadata::unit).to_owned(),
                row.amount.to_string(),
                row.count.to_string(),
            ]);
        }
    }
    rows
}

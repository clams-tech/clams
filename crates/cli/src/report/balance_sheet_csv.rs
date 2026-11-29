#![doc = "CSV records of balance-sheet account views and asset totals with exact native quantities."]

use clams_engine::balance_sheet::{BalanceSheetReceipt, NetworkBalanceSheet};
use clams_ledger::{EntrySide, Instrument, balances::NetBalance};
use clams_reports::{
    AssetMetadata,
    account_balances::{AccountAssetRow, AccountBalanceRow, BalanceQuantities},
};

use super::{account_kind, balance_status, journal_coverage};

const HEADER: [&str; 25] = [
    "record_type",
    "network",
    "as_of_utc",
    "status",
    "coverage",
    "account_id",
    "account_key",
    "account_label",
    "account_kind",
    "asset_id",
    "asset_code",
    "unit",
    "view",
    "connection_id",
    "connection_label",
    "connection_deleted",
    "instrument_kind",
    "instrument_id",
    "instrument_label",
    "movement_debits",
    "movement_credits",
    "opening_side",
    "opening_amount",
    "observed_side",
    "observed_amount",
];

#[doc = "One header, then each network's account view records followed by its asset totals."]
pub(super) fn records(receipt: &BalanceSheetReceipt) -> Vec<Vec<String>> {
    let mut records = vec![HEADER.map(str::to_owned).to_vec()];
    for section in &receipt.networks {
        for account in section.report.account_balances().accounts() {
            for asset in account.assets() {
                account_records(&mut records, section, account, asset);
            }
        }
        for total in section.report.totals() {
            for (view, net) in [
                ("assets", total.assets()),
                ("liabilities", total.liabilities()),
                ("equity", total.equity()),
                ("unclosed_earnings", total.unclosed_earnings()),
                ("total_equity", total.total_equity()),
                (
                    "total_liabilities_and_equity",
                    total.total_liabilities_and_equity(),
                ),
                ("residual", total.residual()),
            ] {
                let mut record = prefix(section, "total");
                record.extend(empty(4));
                record.extend(asset_columns(total.asset()));
                record.push(view.to_owned());
                record.extend(empty(10));
                record.extend(net_columns(net));
                records.push(record);
            }
        }
    }
    records
}

fn account_records(
    records: &mut Vec<Vec<String>>,
    section: &NetworkBalanceSheet,
    account: &AccountBalanceRow,
    asset: &AccountAssetRow,
) {
    let base = || {
        let row = account.account();
        let mut record = prefix(section, "account");
        record.extend([
            row.id().to_string(),
            row.key().as_str().to_owned(),
            row.label().as_str().to_owned(),
            account_kind(row.kind()).to_owned(),
        ]);
        record.extend(asset_columns(asset.asset()));
        record
    };
    if let Some(direct) = asset.direct() {
        let mut record = base();
        record.push("direct".to_owned());
        record.extend(empty(6));
        record.extend(quantity_columns(direct));
        records.push(record);
    }
    let mut record = base();
    record.push("subtree".to_owned());
    record.extend(empty(6));
    record.extend(quantity_columns(asset.subtree()));
    records.push(record);
    for connection in asset.connections() {
        let mut record = base();
        let instrument = connection.instrument();
        record.push(
            if instrument.is_some() {
                "instrument"
            } else {
                "connection"
            }
            .to_owned(),
        );
        record.extend([
            connection.connection().id().to_string(),
            connection.connection().label().to_owned(),
            connection.connection().is_deleted().to_string(),
            instrument
                .map(|instrument| instrument.kind().as_str().to_owned())
                .unwrap_or_default(),
            instrument.map(Instrument::reference).unwrap_or_default(),
            connection.instrument_label().unwrap_or_default().to_owned(),
        ]);
        record.extend(quantity_columns(connection.quantities()));
        records.push(record);
    }
}

fn prefix(section: &NetworkBalanceSheet, record_type: &str) -> Vec<String> {
    let balances = section.report.account_balances();
    vec![
        record_type.to_owned(),
        section.network.clone(),
        balances.as_of().to_rfc3339(),
        balance_status(balances.status()).to_owned(),
        journal_coverage(balances.coverage()).to_owned(),
    ]
}

fn asset_columns(asset: &AssetMetadata) -> [String; 3] {
    [
        asset.id().to_string(),
        asset.code().to_owned(),
        asset.unit().to_owned(),
    ]
}

fn quantity_columns(quantities: BalanceQuantities) -> Vec<String> {
    let mut columns = vec![
        quantities.movement_debits().to_string(),
        quantities.movement_credits().to_string(),
    ];
    columns.extend(
        quantities
            .opening()
            .map_or_else(|| [String::new(), String::new()], net_columns),
    );
    columns.extend(net_columns(quantities.observed_net()));
    columns
}

fn net_columns(net: NetBalance) -> [String; 2] {
    [
        net.side().map_or("", EntrySide::as_str).to_owned(),
        net.amount().to_string(),
    ]
}

fn empty(count: usize) -> impl Iterator<Item = String> {
    std::iter::repeat_n(String::new(), count)
}

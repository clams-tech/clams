#![doc = "Exact account, subtree and connection alternatives in balance-history CSV."]

use std::io::Write;

use clams_ledger::{EntrySide, Instrument};

use super::{
    BalanceHistoryCsvError,
    records::{self, Record},
};
use crate::{
    account_balances::{AccountAssetRow, AccountBalanceRow, BalanceQuantities},
    balance_history::BalanceHistorySample,
};

pub(super) fn write_accounts(
    csv: &mut csv::Writer<&mut dyn Write>,
    network: &str,
    sample: &BalanceHistorySample,
) -> Result<(), BalanceHistoryCsvError> {
    for account in sample.accounts() {
        if account.assets().is_empty() {
            records::write(csv, account_record(network, sample, account))?;
        }
        for asset in account.assets() {
            write_asset(csv, network, sample, account, asset)?;
        }
    }
    Ok(())
}

fn write_asset(
    csv: &mut csv::Writer<&mut dyn Write>,
    network: &str,
    sample: &BalanceHistorySample,
    account: &AccountBalanceRow,
    asset: &AccountAssetRow,
) -> Result<(), BalanceHistoryCsvError> {
    for (view, quantities) in [
        ("direct", asset.direct()),
        ("subtree", Some(asset.subtree())),
    ] {
        if let Some(quantities) = quantities {
            let mut record = asset_record(network, sample, account, asset);
            record.view = Some(view);
            quantities_record(&mut record, sample, quantities);
            records::write(csv, record)?;
        }
    }
    for connection in asset.connections() {
        let instrument = connection.instrument();
        let mut record = asset_record(network, sample, account, asset);
        record.view = Some(if instrument.is_some() {
            "instrument"
        } else {
            "connection"
        });
        record.connection_id = Some(connection.connection().id().to_string());
        record.connection_label = Some(connection.connection().label());
        record.instrument_kind = instrument.map(|instrument| instrument.kind().as_str());
        record.instrument_id = instrument.map(Instrument::reference);
        record.instrument_label = connection.instrument_label();
        quantities_record(&mut record, sample, connection.quantities());
        records::write(csv, record)?;
    }
    Ok(())
}

fn account_record<'a>(
    network: &'a str,
    sample: &'a BalanceHistorySample,
    row: &'a AccountBalanceRow,
) -> Record<'a> {
    let account = row.account();
    Record {
        kind: "account",
        account_key: Some(account.key().as_str()),
        account_label: Some(account.label().as_str()),
        ..records::base(network, sample)
    }
}

fn asset_record<'a>(
    network: &'a str,
    sample: &'a BalanceHistorySample,
    account: &'a AccountBalanceRow,
    asset: &'a AccountAssetRow,
) -> Record<'a> {
    Record {
        asset_code: Some(asset.asset().code()),
        unit: Some(asset.asset().unit()),
        ..account_record(network, sample, account)
    }
}

fn quantities_record(
    record: &mut Record<'_>,
    sample: &BalanceHistorySample,
    quantities: BalanceQuantities,
) {
    record.movement_debits = Some(quantities.movement_debits().to_string());
    record.movement_credits = Some(quantities.movement_credits().to_string());
    let observed = quantities.observed_net();
    record.observed_side = observed.side().map(EntrySide::as_str);
    record.observed_amount = Some(observed.amount().to_string());
    if sample.closing_accounts().is_some() {
        record.closing_side = observed.side().map(EntrySide::as_str);
        record.closing_amount = Some(observed.amount().to_string());
    }
}

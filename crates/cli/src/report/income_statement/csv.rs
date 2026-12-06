#![doc = "CSV records for standalone income statements and optional calendar period breakdowns."]

use super::json::format_signed_native;
use super::{IncomeStatementData, StatementTotals};
use crate::report::fiat::format_signed_fiat;
use crate::storage::CliResult;

pub(super) fn records(data: &IncomeStatementData) -> CliResult<Vec<Vec<String>>> {
    let mut header = vec![
        "network".to_owned(),
        "period_from".to_owned(),
        "period_to".to_owned(),
        "section".to_owned(),
        "account_key".to_owned(),
        "account_label".to_owned(),
        "asset_code".to_owned(),
        "native_amount".to_owned(),
        "posting_count".to_owned(),
    ];
    for fiat in &data.fiats {
        header.push(format!("fiat_{}", fiat.as_str()));
        header.push(format!("fiat_{}_status", fiat.as_str()));
    }
    let mut rows = vec![header];
    for network in &data.networks {
        let from_str = data
            .from
            .map(clams_ledger::Timestamp::to_rfc3339)
            .unwrap_or_default();
        let to_str = data
            .to
            .map(clams_ledger::Timestamp::to_rfc3339)
            .unwrap_or_default();
        push_rows(
            &mut rows,
            &network.network,
            &from_str,
            &to_str,
            &network.totals,
            data,
        )?;
        for period in &network.periods {
            push_rows(
                &mut rows,
                &network.network,
                &period.from.to_rfc3339(),
                &period.to.to_rfc3339(),
                &period.totals,
                data,
            )?;
        }
    }
    Ok(rows)
}

fn push_rows(
    rows: &mut Vec<Vec<String>>,
    network: &str,
    from: &str,
    to: &str,
    totals: &StatementTotals,
    data: &IncomeStatementData,
) -> CliResult<()> {
    for (section_name, accounts) in [("income", &totals.income), ("expense", &totals.expenses)] {
        for (id, acct_totals) in accounts {
            let (key, label) = data.chart.get(*id).map_or_else(
                || (id.to_string(), id.to_string()),
                |acct| {
                    (
                        acct.key().as_str().to_owned(),
                        acct.label().as_str().to_owned(),
                    )
                },
            );
            for (asset_id, value) in &acct_totals.native_by_asset {
                let (code, precision) = data.assets.get(asset_id).map_or_else(
                    || (asset_id.to_string(), 8),
                    |a| (a.code().to_owned(), a.precision()),
                );
                let mut row = vec![
                    network.to_owned(),
                    from.to_owned(),
                    to.to_owned(),
                    section_name.to_owned(),
                    key.clone(),
                    label.clone(),
                    code,
                    format_signed_native(*value, precision)?,
                    acct_totals.posting_count.to_string(),
                ];
                for fiat in &data.fiats {
                    let bucket = acct_totals
                        .fiat
                        .get(fiat.as_str())
                        .cloned()
                        .unwrap_or_default();
                    row.push(format_signed_fiat(bucket.total)?);
                    row.push(bucket.status().to_owned());
                }
                rows.push(row);
            }
        }
    }
    Ok(())
}

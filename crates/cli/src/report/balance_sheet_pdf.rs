#![doc = "The balance sheet as PDF sections: each network's cutoff, status and origin, its asset totals and its account views, then the retained issues."]

use clams_engine::balance_sheet::{BalanceSheetReceipt, NetworkBalanceSheet};
use clams_reports::{
    AssetMetadata,
    account_balances::{AccountAssetRow, AccountBalanceRow, BalanceQuantities},
    document::{Block, Section},
};

use super::document::{fields, issues, section, table};
use super::human::{connection_text, net, origin_text};
use super::{account_kind, balance_status, journal_coverage, normal_balance};
use crate::storage::CliResult;

#[doc = "The document title of a balance sheet PDF."]
pub(super) const TITLE: &str = "Balance sheet";

#[doc = "Column headings of the movement, opening and observed quantity cells."]
pub(super) const QUANTITY_HEADINGS: [&str; 4] =
    ["Movement debit", "Movement credit", "Opening", "Observed"];

#[doc = "The sections of a balance sheet PDF."]
pub(super) fn sections(
    receipt: &BalanceSheetReceipt,
    assets: &[AssetMetadata],
) -> CliResult<Vec<Section>> {
    let mut sections = receipt
        .networks
        .iter()
        .map(|network| network_section(receipt, assets, network))
        .collect::<Vec<_>>();
    sections.push(issues(
        &receipt.issues,
        Some(receipt.generation.issue_count),
        receipt.issue_evidence_complete,
    )?);
    Ok(sections)
}

fn network_section(
    receipt: &BalanceSheetReceipt,
    assets: &[AssetMetadata],
    network: &NetworkBalanceSheet,
) -> Section {
    let balances = network.report.account_balances();
    let mut summary = vec![
        ("Cutoff (inclusive)", balances.as_of().to_rfc3339()),
        ("Status", balance_status(balances.status()).to_owned()),
        ("Coverage", journal_coverage(balances.coverage()).to_owned()),
        ("Origin", origin_text(balances.origin())),
    ];
    summary.extend(assets.iter().map(|asset| ("Asset", asset_text(asset))));
    summary.push(("Excluded journals", receipt.excluded_journals.to_string()));
    let totals = network
        .report
        .totals()
        .iter()
        .map(|total| {
            vec![
                format!("{} ({})", total.asset().code(), total.asset().unit()),
                net(total.assets()),
                net(total.liabilities()),
                net(total.equity()),
                net(total.unclosed_earnings()),
                net(total.residual()),
            ]
        })
        .collect();
    let rows = balances.accounts().iter().flat_map(account_rows).collect();
    let mut header = vec!["Account", "Kind", "Asset", "View"];
    header.extend(QUANTITY_HEADINGS);
    section(
        format!("Network: {}", network.network),
        vec![
            fields(summary),
            Block::Heading("Totals".to_owned()),
            table(
                &[
                    "Asset",
                    "Assets",
                    "Liabilities",
                    "Equity",
                    "Unclosed earnings",
                    "Residual",
                ],
                totals,
            ),
            Block::Heading("Accounts".to_owned()),
            Block::Paragraph(
                "Direct and subtree are overlapping views; do not add them together. Connection and instrument rows are direct alternatives; they overlap direct totals and are separate from subtree totals."
                    .to_owned(),
            ),
            table(&header, rows),
        ],
    )
}

fn asset_text(asset: &AssetMetadata) -> String {
    format!(
        "{} ({}, {}, precision {})",
        asset.id(),
        asset.code(),
        asset.unit(),
        asset.precision()
    )
}

fn account_rows(row: &AccountBalanceRow) -> Vec<Vec<String>> {
    let account = row.account();
    let label = format!("{} {}", account.key(), account.label());
    let kind = format!(
        "{} ({})",
        account_kind(account.kind()),
        normal_balance(account.normal_balance())
    );
    if row.assets().is_empty() {
        let mut cells = vec![
            label,
            kind,
            String::new(),
            "no observed asset rows".to_owned(),
        ];
        cells.extend(std::iter::repeat_n(String::new(), QUANTITY_HEADINGS.len()));
        return vec![cells];
    }
    row.assets()
        .iter()
        .flat_map(asset_rows)
        .map(|(asset, view, quantities)| {
            let mut cells = vec![label.clone(), kind.clone(), asset, view];
            cells.extend(quantity_cells(quantities));
            cells
        })
        .collect()
}

fn asset_rows(asset: &AccountAssetRow) -> Vec<(String, String, Option<BalanceQuantities>)> {
    let name = format!(
        "{} ({}, precision {})",
        asset.asset().code(),
        asset.asset().unit(),
        asset.asset().precision()
    );
    let mut rows = vec![
        (name.clone(), "direct".to_owned(), asset.direct()),
        (name.clone(), "subtree".to_owned(), Some(asset.subtree())),
    ];
    rows.extend(asset.connections().iter().map(|connection| {
        (
            name.clone(),
            connection_text(connection),
            Some(connection.quantities()),
        )
    }));
    rows
}

#[doc = "The movement, opening and observed cells of `quantities`; an absent view says so."]
pub(super) fn quantity_cells(quantities: Option<BalanceQuantities>) -> Vec<String> {
    let Some(quantities) = quantities else {
        return vec![
            "absent".to_owned(),
            String::new(),
            String::new(),
            String::new(),
        ];
    };
    vec![
        quantities.movement_debits().to_string(),
        quantities.movement_credits().to_string(),
        quantities
            .opening()
            .map_or_else(|| "unknown".to_owned(), net),
        net(quantities.observed_net()),
    ]
}

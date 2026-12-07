#![doc = "The balance history document, shown on the terminal and drawn as a PDF: the calendar, then per network the sample status summary and canonical account balances at each cutoff, then the retained issues."]

use std::collections::BTreeMap;

use clams_chart::{AccountKind, NormalBalance};
use clams_engine::EngineRead;
use clams_engine::balance_history::{BalanceHistoryReceipt, BalanceHistoryRequest};
use clams_ledger::{AccountId, AssetId, Decimal, Zone, balances::NetBalance};
use clams_rates::FiatCode;
use clams_reports::{
    AssetMetadata,
    balance_history::BalanceHistorySample,
    document::{Block, Section, Table},
};

use crate::{
    args::report::BtcDisplayUnit,
    display::zoned,
    report::{
        balance_sheet_document::TREE_NOTE,
        balance_text::{
            OWN_POSTINGS, asset_balance, asset_label, indented, origin_text, rows_have_sub_satoshi,
            tree,
        },
        document::{fields, issues, push_fractional_sat_note, section, table},
        journal_coverage,
    },
    storage::CliResult,
};

#[doc = "The document title of balance history."]
pub(super) const TITLE: &str = "Balance history";

#[doc = "Most cutoffs side by side: a document table has at most 16 columns, two of them for the account and asset."]
const MAX_CUTOFFS_PER_TABLE: usize = 14;

#[doc = "Human and PDF presentation options for balance history."]
#[derive(Clone, Copy)]
pub(super) struct DisplayOptions {
    pub detail: bool,
    pub consolidate: bool,
    pub btc_unit: BtcDisplayUnit,
}

#[doc = "The sections of balance history."]
pub(super) fn sections(
    read: &EngineRead<'_>,
    receipt: &BalanceHistoryReceipt,
    request: &BalanceHistoryRequest,
    fiats: &[FiatCode],
    display: DisplayOptions,
) -> CliResult<Vec<Section>> {
    let zone = request.timezone;
    let mut calendar_fields = vec![
        ("From (inclusive)", zoned(request.from, zone)),
        ("To (inclusive)", zoned(request.to, zone)),
        ("Interval", request.interval.as_str().to_owned()),
        ("Timezone", zone.to_string()),
        ("Source journals", receipt.scanned_journals.to_string()),
    ];
    if receipt.excluded_journals > 0 {
        calendar_fields.push(("Excluded journals", receipt.excluded_journals.to_string()));
    }
    let mut sections = vec![section(
        "Calendar",
        vec![
            fields(calendar_fields),
            Block::Paragraph(TREE_NOTE.to_owned()),
        ],
    )];
    let include_pnl = display.detail || request.postings.account.is_some();
    if display.consolidate {
        sections.extend(
            crate::report::consolidate::history::balance_history_sections(
                read,
                receipt,
                fiats,
                zone,
                display.btc_unit,
            )?,
        );
    }
    let mut pricer = crate::report::fiat::FiatPricer::default();
    for network in &receipt.networks {
        let mut blocks = vec![status_block(&network.samples, zone)];
        blocks.extend(balance_tables(
            &network.samples,
            zone,
            include_pnl,
            display.btc_unit,
        ));
        if !fiats.is_empty()
            && let Some(fiat_table) =
                fiat_summary_table(read, &mut pricer, &network.samples, fiats, zone)?
        {
            blocks.push(Block::Heading("Fiat asset totals".to_owned()));
            blocks.push(fiat_table);
        }
        let has_fraction = network
            .samples
            .iter()
            .any(|sample| rows_have_sub_satoshi(sample.accounts()));
        push_fractional_sat_note(&mut blocks, display.btc_unit, has_fraction);
        sections.push(section(format!("Network: {}", network.network), blocks));
    }
    sections.push(issues(
        &receipt.issues,
        receipt.generation.issue_count,
        receipt.issue_evidence_complete,
    )?);
    Ok(sections)
}

fn fiat_summary_table(
    read: &EngineRead<'_>,
    pricer: &mut crate::report::fiat::FiatPricer,
    samples: &[BalanceHistorySample],
    fiats: &[FiatCode],
    zone: Zone,
) -> CliResult<Option<Block>> {
    if samples.is_empty() || fiats.is_empty() {
        return Ok(None);
    }
    let mut headings: Vec<&str> = vec!["As of"];
    for fiat in fiats {
        headings.push(fiat.as_str());
    }
    let mut rows = Vec::with_capacity(samples.len());
    for sample in samples {
        let mut items: Vec<(Option<&str>, Decimal)> = Vec::new();
        for account in sample.accounts() {
            if account.account().kind() != AccountKind::Asset
                || account.account().parent_id().is_some()
            {
                continue;
            }
            for asset_row in account.assets() {
                let signed = crate::report::fiat::signed_net(
                    asset_row.subtree().observed_net(),
                    NormalBalance::Debit,
                )?;
                items.push((Some(asset_row.asset().code()), signed));
            }
        }
        let valued = pricer.value_items(read, fiats, sample.as_of(), &items, None)?;
        let mut cells = vec![cutoff_heading(sample, zone)];
        for fiat in fiats {
            let cell = valued
                .get(fiat.as_str())
                .and_then(|v| v.get("value"))
                .and_then(serde_json::Value::as_str)
                .map_or_else(|| "-".to_owned(), str::to_owned);
            cells.push(cell);
        }
        rows.push(cells);
    }
    Ok(Some(table(&headings, rows)))
}

#[doc = "Summarizes uniform cutoff status in fields, expanding to a per-cutoff table only when samples differ."]
fn status_block(samples: &[BalanceHistorySample], zone: Zone) -> Block {
    let Some(first) = samples.first() else {
        return Block::Paragraph("No cutoffs.".to_owned());
    };
    let first_key = status_key(first);
    if samples.iter().all(|sample| status_key(sample) == first_key) {
        let range = if let Some(last) = samples.last().filter(|_| samples.len() > 1) {
            format!(
                "{} ({} to {})",
                samples.len(),
                cutoff_heading(first, zone),
                cutoff_heading(last, zone)
            )
        } else {
            zoned(first.as_of(), zone)
        };
        return fields([
            ("Cutoffs", range),
            ("Status", first.status().as_str().to_owned()),
            ("Coverage", journal_coverage(first.coverage()).to_owned()),
            ("Origin", origin_text(first.origin())),
            ("Closing", closing_label(first).to_owned()),
        ]);
    }
    let rows = samples
        .iter()
        .map(|sample| {
            vec![
                zoned(sample.as_of(), zone),
                sample.status().as_str().to_owned(),
                journal_coverage(sample.coverage()).to_owned(),
                origin_text(sample.origin()),
                closing_label(sample).to_owned(),
            ]
        })
        .collect();
    table(
        &[
            "Cutoff (inclusive)",
            "Status",
            "Coverage",
            "Origin",
            "Closing",
        ],
        rows,
    )
}

fn status_key(sample: &BalanceHistorySample) -> (&'static str, &'static str, String, bool) {
    (
        sample.status().as_str(),
        journal_coverage(sample.coverage()),
        origin_text(sample.origin()),
        sample.closing_accounts().is_some(),
    )
}

fn closing_label(sample: &BalanceHistorySample) -> &'static str {
    if sample.closing_accounts().is_some() {
        "available"
    } else {
        "unavailable"
    }
}

#[doc = "Balances of every selected account and asset with postings, as columns of cutoffs split across tables."]
fn balance_tables(
    samples: &[BalanceHistorySample],
    zone: Zone,
    include_pnl: bool,
    btc_unit: BtcDisplayUnit,
) -> Vec<Block> {
    let lines = account_lines(samples, include_pnl);
    if lines.is_empty() {
        return vec![Block::Paragraph(
            "No account has postings at any cutoff.".to_owned(),
        )];
    }
    even_chunks(samples)
        .into_iter()
        .map(|chunk| {
            let balances = chunk.iter().map(sample_balances).collect::<Vec<_>>();
            let mut header = vec!["Account".to_owned(), "Asset".to_owned()];
            header.extend(chunk.iter().map(|sample| cutoff_heading(sample, zone)));
            let rows = lines
                .iter()
                .map(|line| {
                    let mut cells = vec![line.label.clone(), asset_label(&line.asset, btc_unit)];
                    cells.extend(balances.iter().map(|balances| {
                        balances
                            .get(&(line.account, line.asset.id(), line.view))
                            .map_or_else(String::new, |net| {
                                asset_balance(*net, line.normal, &line.asset, btc_unit)
                            })
                    }));
                    cells
                })
                .collect();
            Block::Table(Table { header, rows })
        })
        .collect()
}

#[doc = "`samples` in the fewest tables of at most [`MAX_CUTOFFS_PER_TABLE`] cutoffs, whose sizes differ by at most one, so no table is a short remainder."]
fn even_chunks(samples: &[BalanceHistorySample]) -> Vec<&[BalanceHistorySample]> {
    let count = samples.len().div_ceil(MAX_CUTOFFS_PER_TABLE).max(1);
    let base = samples.len().checked_div(count).unwrap_or_default();
    let longer = samples.len().checked_rem(count).unwrap_or_default();
    let mut rest = samples;
    (0..count)
        .map(|index| {
            let size = if index < longer {
                base.saturating_add(1)
            } else {
                base
            };
            let (chunk, tail) = rest.split_at(size.min(rest.len()));
            rest = tail;
            chunk
        })
        .collect()
}

#[doc = "Which balance of an account a line shows: with its subaccounts, or its own postings alone."]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum View {
    Subtree,
    Own,
}

#[doc = "One account, asset and view of the balance tables."]
struct AccountLine {
    account: AccountId,
    view: View,
    label: String,
    normal: NormalBalance,
    asset: AssetMetadata,
}

#[doc = "An asset an account holds at some cutoff, and whether its own postings ever differ from its subtree."]
struct Held {
    asset: AssetMetadata,
    own_differs: bool,
}

#[doc = "Every account and asset with postings at some cutoff, in canonical statement order and tree order; an account whose own postings differ from its subtree also gets an own-postings line."]
fn account_lines(samples: &[BalanceHistorySample], include_pnl: bool) -> Vec<AccountLine> {
    let Some(last) = samples.last() else {
        return Vec::new();
    };
    let mut held = BTreeMap::<AccountId, BTreeMap<AssetId, Held>>::new();
    for row in samples.iter().flat_map(BalanceHistorySample::accounts) {
        let assets = held.entry(row.account().id()).or_default();
        for asset in row.assets() {
            let entry = assets.entry(asset.asset().id()).or_insert_with(|| Held {
                asset: asset.asset().clone(),
                own_differs: false,
            });
            entry.own_differs |= asset.direct().is_some_and(|own| own != asset.subtree());
        }
    }
    let kinds: &[AccountKind] = if include_pnl {
        &[
            AccountKind::Asset,
            AccountKind::Liability,
            AccountKind::Equity,
            AccountKind::Income,
            AccountKind::Expense,
        ]
    } else {
        &[
            AccountKind::Asset,
            AccountKind::Liability,
            AccountKind::Equity,
        ]
    };
    let mut lines = Vec::new();
    for &kind in kinds {
        let rows = last
            .accounts()
            .iter()
            .filter(|row| row.account().kind() == kind)
            .cloned()
            .collect::<Vec<_>>();
        for (row, depth) in tree(&rows) {
            let account = row.account();
            let Some(assets) = held.remove(&account.id()) else {
                continue;
            };
            for held in assets.into_values() {
                let mut views = vec![(View::Subtree, indented(account.label().as_str(), depth))];
                if held.own_differs {
                    views.push((View::Own, indented(OWN_POSTINGS, depth.saturating_add(1))));
                }
                lines.extend(views.into_iter().map(|(view, label)| AccountLine {
                    account: account.id(),
                    view,
                    label,
                    normal: account.normal_balance(),
                    asset: held.asset.clone(),
                }));
            }
        }
    }
    lines
}

fn sample_balances(
    sample: &BalanceHistorySample,
) -> BTreeMap<(AccountId, AssetId, View), NetBalance> {
    let mut balances = BTreeMap::new();
    for row in sample.accounts() {
        for asset in row.assets() {
            let key = |view| (row.account().id(), asset.asset().id(), view);
            balances.insert(key(View::Subtree), asset.subtree().observed_net());
            if let Some(own) = asset.direct() {
                balances.insert(key(View::Own), own.observed_net());
            }
        }
    }
    balances
}

#[doc = "A cutoff as a column heading: its date when it falls exactly at midnight in the report's zone, else its time too, with any nonzero fraction."]
fn cutoff_heading(sample: &BalanceHistorySample, zone: Zone) -> String {
    crate::display::zoned_wall(sample.as_of(), zone)
}

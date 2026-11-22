#![doc = "The balance history document, shown on the terminal and drawn as a PDF: the calendar, then per network the sample statuses and the account balances at each cutoff, then the retained issues."]

use std::collections::BTreeMap;

use clams_chart::NormalBalance;
use clams_engine::balance_history::{BalanceHistoryReceipt, BalanceHistoryRequest};
use clams_ledger::{AccountId, AssetId, Zone, balances::NetBalance};
use clams_reports::{
    AssetMetadata,
    balance_history::BalanceHistorySample,
    document::{Block, Section, Table},
};

use crate::{
    display::{balance, zoned},
    report::{
        balance_sheet_document::TREE_NOTE,
        balance_text::{OWN_POSTINGS, asset_text, indented, origin_text, tree},
        document::{fields, issues, section, table},
        journal_coverage,
    },
    storage::CliResult,
};

#[doc = "The document title of balance history."]
pub(super) const TITLE: &str = "Balance history";

#[doc = "Most cutoffs side by side: a document table has at most 16 columns, two of them for the account and asset."]
const MAX_CUTOFFS_PER_TABLE: usize = 14;

#[doc = "The sections of balance history."]
pub(super) fn sections(
    receipt: &BalanceHistoryReceipt,
    request: &BalanceHistoryRequest,
) -> CliResult<Vec<Section>> {
    let zone = request.timezone;
    let mut sections = vec![section(
        "Calendar",
        vec![
            fields([
                ("From (inclusive)", zoned(request.from, zone)),
                ("To (inclusive)", zoned(request.to, zone)),
                ("Interval", request.interval.as_str().to_owned()),
                ("Timezone", zone.to_string()),
                ("Source journals", receipt.scanned_journals.to_string()),
                ("Excluded journals", receipt.excluded_journals.to_string()),
            ]),
            Block::Paragraph(TREE_NOTE.to_owned()),
        ],
    )];
    for network in &receipt.networks {
        let mut blocks = vec![status_table(&network.samples, zone)];
        blocks.extend(balance_tables(&network.samples, zone));
        sections.push(section(format!("Network: {}", network.network), blocks));
    }
    sections.push(issues(
        &receipt.issues,
        receipt.generation.issue_count,
        receipt.issue_evidence_complete,
    )?);
    Ok(sections)
}

fn status_table(samples: &[BalanceHistorySample], zone: Zone) -> Block {
    let rows = samples
        .iter()
        .map(|sample| {
            let closing = if sample.closing_accounts().is_some() {
                "available"
            } else {
                "unavailable"
            };
            vec![
                zoned(sample.as_of(), zone),
                sample.status().as_str().to_owned(),
                journal_coverage(sample.coverage()).to_owned(),
                origin_text(sample.origin()),
                closing.to_owned(),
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

#[doc = "Balances of every account and asset with postings, as columns of cutoffs split across tables."]
fn balance_tables(samples: &[BalanceHistorySample], zone: Zone) -> Vec<Block> {
    let lines = account_lines(samples);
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
                    let mut cells = vec![line.label.clone(), asset_text(&line.asset)];
                    cells.extend(balances.iter().map(|balances| {
                        balances
                            .get(&(line.account, line.asset.id(), line.view))
                            .map_or_else(String::new, |net| balance(*net, line.normal))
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

#[doc = "Every account and asset with postings at some cutoff, in tree order and then asset order; an account whose own postings differ from its subtree also gets an own-postings line."]
fn account_lines(samples: &[BalanceHistorySample]) -> Vec<AccountLine> {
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
    let mut lines = Vec::new();
    for (row, depth) in tree(last.accounts()) {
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
    let local = sample.as_of().with_timezone(&zone);
    if local.format("%H:%M:%S%.f").to_string() == "00:00:00" {
        local.format("%Y-%m-%d").to_string()
    } else {
        local.format("%Y-%m-%d %H:%M:%S%.f").to_string()
    }
}

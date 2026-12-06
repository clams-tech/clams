#![doc = "Core journal-scanning and transaction-time fiat aggregation for standalone income statements."]

use std::collections::{BTreeMap, BTreeSet};

use clams_chart::{AccountKind, ChartOfAccounts};
use clams_engine::adjusted_journal;
use clams_engine::api::journal::{
    JournalExcludedFilter, JournalPageOrder, JournalPageQuery, JournalReadLimits,
};
use clams_engine::{CancellationToken, EngineRead};
use clams_ledger::{AccountId, AssetId, ConnectionId, Decimal, EntrySide, Timestamp, Zone};
use clams_rates::FiatCode;
use clams_reports::{AssetMetadata, UNSCOPED_NETWORK};

use super::{IncomeStatementData, NetworkStatement, PeriodStatement, StatementTotals, buckets};
use crate::args::report::HistoryInterval;
use crate::chart::persisted_chart_with_history;
use crate::report::catalogue;
use crate::report::fiat::FiatPricer;
use crate::storage::CliResult;

pub(super) struct CalcInput<'a> {
    pub read: &'a EngineRead<'a>,
    pub interval: Option<HistoryInterval>,
    pub parsed_from: Option<Timestamp>,
    pub parsed_to: Option<Timestamp>,
    pub timezone: Zone,
    pub fiats: &'a [FiatCode],
    pub selection: &'a clams_reports::account_balances::PostingSelection,
    pub allowed_networks: Option<&'a [String]>,
    pub cancellation: &'a CancellationToken,
}

struct PostingContext<'a> {
    read: &'a EngineRead<'a>,
    fiats: &'a [FiatCode],
    pricer: &'a mut FiatPricer,
    timestamp: Timestamp,
    manual_override: Option<&'a clams_engine::api::event_metadata::EventBtcFiatOverride>,
    asset_code: Option<&'a str>,
    kind: AccountKind,
    account_id: AccountId,
    asset_id: AssetId,
    signed_native: Decimal,
}

struct FoldState<'a> {
    input: &'a CalcInput<'a>,
    chart: &'a ChartOfAccounts,
    assets: &'a BTreeMap<AssetId, AssetMetadata>,
    conn_networks: &'a BTreeMap<ConnectionId, String>,
    allowed_accounts: Option<&'a BTreeSet<AccountId>>,
    buckets: &'a [(Timestamp, Timestamp)],
    pricer: &'a mut FiatPricer,
    by_network: &'a mut BTreeMap<String, NetworkStatement>,
}

pub(super) fn calculate(input: &CalcInput<'_>) -> CliResult<IncomeStatementData> {
    let journals = input.read.journals(JournalReadLimits::default())?;
    let meta = journals.generation_report_metadata()?;
    let connections = journals.generation_connection_metadata()?;
    let chart = persisted_chart_with_history(input.read, &meta.account_definitions)?;
    let assets: BTreeMap<AssetId, AssetMetadata> = catalogue::assets(&meta)?
        .into_iter()
        .map(|a| (a.id(), a))
        .collect();
    let conn_networks: BTreeMap<ConnectionId, String> = connections
        .into_iter()
        .map(|c| {
            (
                c.id,
                c.network.unwrap_or_else(|| UNSCOPED_NETWORK.to_owned()),
            )
        })
        .collect();
    let plan = buckets::compute(
        input.read,
        input.interval,
        input.parsed_from,
        input.parsed_to,
        input.timezone,
    )?;
    let allowed_accounts = subtree_accounts(&chart, input.selection.account);
    let mut query = JournalPageQuery {
        time_from: plan.from,
        time_to: plan.to,
        connection_id: input.selection.connection,
        asset_ids: input.selection.asset.into_iter().collect(),
        excluded: JournalExcludedFilter::Exclude,
        order: JournalPageOrder::Ascending,
        ..JournalPageQuery::default()
    };
    let mut pricer = FiatPricer::default();
    let mut by_network = BTreeMap::<String, NetworkStatement>::new();
    let mut scanned_journals = 0_u64;
    loop {
        if input.cancellation.is_cancelled() {
            return Err("income statement cancelled".into());
        }
        let page = journals.page(&query)?;
        let mut state = FoldState {
            input,
            chart: &chart,
            assets: &assets,
            conn_networks: &conn_networks,
            allowed_accounts: allowed_accounts.as_ref(),
            buckets: &plan.buckets,
            pricer: &mut pricer,
            by_network: &mut by_network,
        };
        for event in &page.items {
            scanned_journals = scanned_journals.saturating_add(1);
            fold_event(event, &mut state)?;
        }
        let Some(next) = page.next else {
            break;
        };
        query.after = Some(next);
    }
    let root_info = input.read.root_info()?;
    let generation = input.read.fresh_generation()?.generation.0;
    Ok(IncomeStatementData {
        from: input.parsed_from,
        to: input.parsed_to,
        interval: input.interval.map(|i| {
            let cal: clams_reports::balance_history::CalendarInterval = i.into();
            cal.as_str()
        }),
        timezone: input.timezone,
        fiats: input.fiats.to_vec(),
        scanned_journals,
        networks: by_network.into_values().collect(),
        chart,
        assets,
        generation,
        root_revision: root_info.data_revision.0,
    })
}

fn fold_event(
    event: &clams_engine::api::journal::JournalEvent,
    state: &mut FoldState<'_>,
) -> CliResult<()> {
    let effective = adjusted_journal(event)?;
    let timestamp = event.journal.timestamp();
    let bucket_idx = buckets::index_of(state.buckets, timestamp);
    for posting in effective.postings() {
        if !posting_matches(posting, state.input.selection, state.allowed_accounts) {
            continue;
        }
        let Some(account) = state.chart.get(posting.account_id()) else {
            continue;
        };
        if !matches!(account.kind(), AccountKind::Income | AccountKind::Expense) {
            continue;
        }
        let network = state
            .conn_networks
            .get(&posting.connection_id())
            .cloned()
            .unwrap_or_else(|| UNSCOPED_NETWORK.to_owned());
        if state
            .input
            .allowed_networks
            .is_some_and(|allowed| !allowed.iter().any(|n| n == &network))
        {
            continue;
        }
        let signed = signed_pnl_amount(account.kind(), posting.side(), posting.amount().value())?;
        let asset_code = state
            .assets
            .get(&posting.asset_id())
            .map(AssetMetadata::code);
        let net_stmt = state
            .by_network
            .entry(network.clone())
            .or_insert_with(|| init_network(network, state.buckets));
        let mut ctx = PostingContext {
            read: state.input.read,
            fiats: state.input.fiats,
            pricer: state.pricer,
            timestamp,
            manual_override: event.metadata.btc_fiat_override.as_ref(),
            asset_code,
            kind: account.kind(),
            account_id: posting.account_id(),
            asset_id: posting.asset_id(),
            signed_native: signed,
        };
        apply_posting(&mut net_stmt.totals, &mut ctx)?;
        if let Some(idx) = bucket_idx
            && let Some(period) = net_stmt.periods.get_mut(idx)
        {
            apply_posting(&mut period.totals, &mut ctx)?;
        }
    }
    Ok(())
}

fn init_network(network: String, buckets: &[(Timestamp, Timestamp)]) -> NetworkStatement {
    NetworkStatement {
        network,
        totals: StatementTotals::default(),
        periods: buckets
            .iter()
            .map(|(from, to)| PeriodStatement {
                from: *from,
                to: *to,
                totals: StatementTotals::default(),
            })
            .collect(),
    }
}

fn subtree_accounts(
    chart: &ChartOfAccounts,
    root: Option<AccountId>,
) -> Option<BTreeSet<AccountId>> {
    let root = root?;
    let mut allowed = BTreeSet::new();
    for account in chart.accounts() {
        let mut cursor = Some(account.id());
        while let Some(id) = cursor {
            if id == root {
                allowed.insert(account.id());
                break;
            }
            cursor = chart.get(id).and_then(clams_chart::Account::parent_id);
        }
    }
    Some(allowed)
}

fn posting_matches(
    posting: &clams_ledger::Posting,
    selection: &clams_reports::account_balances::PostingSelection,
    allowed_accounts: Option<&BTreeSet<AccountId>>,
) -> bool {
    if selection
        .connection
        .is_some_and(|c| c != posting.connection_id())
    {
        return false;
    }
    if selection.asset.is_some_and(|a| a != posting.asset_id()) {
        return false;
    }
    if allowed_accounts.is_some_and(|set| !set.contains(&posting.account_id())) {
        return false;
    }
    true
}

fn signed_pnl_amount(kind: AccountKind, side: EntrySide, raw: Decimal) -> CliResult<Decimal> {
    let positive = matches!(
        (kind, side),
        (AccountKind::Income, EntrySide::Credit) | (AccountKind::Expense, EntrySide::Debit)
    );
    if positive {
        Ok(raw)
    } else {
        Decimal::ZERO
            .checked_sub(raw)
            .ok_or_else(|| "income statement signed amount overflow".into())
    }
}

fn apply_posting(totals: &mut StatementTotals, ctx: &mut PostingContext<'_>) -> CliResult<()> {
    let (accounts, native_totals, fiat_totals) = match ctx.kind {
        AccountKind::Income => (
            &mut totals.income,
            &mut totals.total_income_native,
            &mut totals.total_income_fiat,
        ),
        AccountKind::Expense => (
            &mut totals.expenses,
            &mut totals.total_expenses_native,
            &mut totals.total_expenses_fiat,
        ),
        AccountKind::Asset | AccountKind::Liability | AccountKind::Equity | _ => return Ok(()),
    };
    let entry = accounts.entry(ctx.account_id).or_default();
    entry.posting_count = entry.posting_count.saturating_add(1);
    let acct_native = entry
        .native_by_asset
        .entry(ctx.asset_id)
        .or_insert(Decimal::ZERO);
    *acct_native = acct_native
        .checked_add(ctx.signed_native)
        .ok_or("account native balance overflow")?;
    let total_native = native_totals.entry(ctx.asset_id).or_insert(Decimal::ZERO);
    *total_native = total_native
        .checked_add(ctx.signed_native)
        .ok_or("statement native balance overflow")?;
    for fiat in ctx.fiats {
        let code = fiat.as_str().to_owned();
        let val = ctx.pricer.value_asset(
            ctx.read,
            fiat,
            ctx.timestamp,
            ctx.asset_code,
            ctx.signed_native,
            ctx.manual_override,
        )?;
        let acct_bucket = entry.fiat.entry(code.clone()).or_default();
        let total_bucket = fiat_totals.entry(code).or_default();
        match val {
            Some(v) => {
                if let Some(amount) = v.value {
                    acct_bucket.add_value(amount)?;
                    total_bucket.add_value(amount)?;
                } else {
                    acct_bucket.record_unpriced(v.status, v.next_command.clone());
                    total_bucket.record_unpriced(v.status, v.next_command);
                }
            }
            None if !ctx.signed_native.is_zero() => {
                acct_bucket.record_unpriced("unpriced_asset", None);
                total_bucket.record_unpriced("unpriced_asset", None);
            }
            None => {}
        }
    }
    Ok(())
}

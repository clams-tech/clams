#![doc = "Projects node operating profit and owned capital from effective published journals and saved choices."]

#[doc = "LND reports channel balances in whole sats, leaving at most 999 msat of rounding."]
const LND_CAPITAL_TOLERANCE_MSAT: u64 = 999;

mod activity;
mod channels;
pub use channels::{ChannelBreakdown, ChannelPnl};
pub use clams_storage_sqlite::LndChannelState;

use crate::effective_journal::effective_journal_cow;
use crate::{CancellationToken, EngineRead, JournalReadError};
use clams_core::lightning_capital::prepare_capital;
use clams_ledger::{Amount, ConnectionId, Timestamp};
use clams_reports::lightning_profitability::{ProfitPeriod, ProfitProjector, ProfitScope};
use clams_reports::lightning_yield::{Annualization, NodeYieldReport};
use clams_reports::time_weighted::{BalancePeriod, TimeWeightedProjector};
use clams_reports::{InputCoverage, ReportCoverage, ReportIssue, ReportIssueKind};
use clams_storage_sqlite::api::journal::{JournalReadLimits, JournalReportQuery};
use clams_storage_sqlite::api::{ConnectionKind, StorageError};

#[doc = "A selected node and exact inclusive-start, exclusive-end period."]
#[non_exhaustive]
#[derive(Clone, Copy)]
pub struct LightningPnlRequest {
    #[doc = "Registered Lightning connection."]
    pub connection: ConnectionId,
    #[doc = "Inclusive start; earlier journals still establish capital."]
    #[doc = "Absent, the period starts at the connection's first journal."]
    pub from: Option<Timestamp>,
    #[doc = "Exclusive end. Absent, the period ends one nanosecond after the connection's last"]
    #[doc = "journal, so every journal is included."]
    pub to: Option<Timestamp>,
    #[doc = "Include native channel attribution and its unattributed remainder."]
    pub channels: bool,
}

impl LightningPnlRequest {
    #[doc = "Creates a Lightning P&L request over the connection's full journal span."]
    #[must_use]
    pub const fn new(connection: ConnectionId) -> Self {
        Self {
            connection,
            from: None,
            to: None,
            channels: false,
        }
    }

    #[doc = "Sets the inclusive start timestamp."]
    #[must_use]
    pub const fn with_from(mut self, from: Option<Timestamp>) -> Self {
        self.from = from;
        self
    }

    #[doc = "Sets the exclusive end timestamp."]
    #[must_use]
    pub const fn with_to(mut self, to: Option<Timestamp>) -> Self {
        self.to = to;
        self
    }

    #[doc = "Sets whether native channel attribution is included."]
    #[must_use]
    pub const fn with_channels(mut self, channels: bool) -> Self {
        self.channels = channels;
        self
    }
}

#[doc = "Node operating result with optional channel attribution from retained source facts."]
#[non_exhaustive]
pub struct LightningPnlReport {
    #[doc = "Inclusive period start, as requested or the connection's first journal."]
    pub from: Timestamp,
    #[doc = "Exclusive period end, as requested or just after the connection's last journal."]
    pub to: Timestamp,
    #[doc = "Selected node's exact profit, capital and yield."]
    pub node: NodeYieldReport,
    #[doc = "Requested native channel results and explicit unattributed amounts."]
    pub channels: Option<ChannelBreakdown>,
}

impl EngineRead<'_> {
    #[doc = "Calculates operating profit and time-weighted capital offline using saved fee and ownership choices."]
    #[doc = "Missing attribution stays explicit; negative capital outside the source tolerance is an error."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid selections, unavailable journals, cancellation, storage or exact arithmetic failures."]
    pub fn lightning_pnl(
        &self,
        request: LightningPnlRequest,
        cancellation: &CancellationToken,
    ) -> Result<LightningPnlReport, JournalReadError> {
        let tolerance = capital_tolerance_msat(self, request.connection)?;
        self.select_active_generation(cancellation)?;
        let reader = self.view().open_journals(JournalReadLimits::default())?;
        let scope = ProfitScope {
            node: request.connection,
            bitcoin_asset: self
                .native_bitcoin_asset()?
                .ok_or_else(|| invalid("Bitcoin is not registered"))?,
        };
        let policy = self.connection_policy(request.connection)?;
        let choices = policy
            .as_ref()
            .and_then(|policy| policy.policy.lightning_profitability.as_ref());
        let capital_choice = choices.and_then(|policy| policy.capital);
        let (from, to) = period(&reader, request)?;
        let mut query = JournalReportQuery {
            connection_id: Some(request.connection),
            asset_ids: vec![scope.bitcoin_asset],
            time_to: Some(to),
            ..Default::default()
        };
        let coverage = report_coverage(self, scope, from, to)?;
        let chart = crate::chart_edit::read_chart(self)?;
        let mut page = reader.report_page(&query)?;
        let (mut profit_projection, mut capital_projection) =
            projections(from, to, coverage, tolerance)?;
        let mut channels = if request.channels {
            Some(channels::Channels::new(
                self.view().channel_catalogue(scope.node)?,
                profit_projection.clone(),
                capital_projection.clone(),
            ))
        } else {
            None
        };
        let max_batch =
            usize::try_from(JournalReadLimits::default().max_journals).unwrap_or(usize::MAX);
        loop {
            let mut facts = if channels.is_some() {
                reader.channel_facts(
                    &page
                        .items
                        .iter()
                        .map(|event| event.journal.id().clone())
                        .collect::<Vec<_>>(),
                    scope.node,
                )?
            } else {
                std::collections::BTreeMap::new()
            };
            let peers = crate::journal_read::LightningUnitPeers::load(
                &reader,
                &page.items,
                scope.bitcoin_asset,
                max_batch,
            )?;
            for event in &page.items {
                check_cancelled(cancellation)?;
                let Some(journal) = effective_journal_cow(event)? else {
                    continue;
                };
                let profit = activity::prepare(event, &journal, scope, &chart, &peers, choices)?;
                let capital = prepare_capital(&journal, scope, &chart, capital_choice);
                if let Some(channels) = &mut channels {
                    let facts_for_journal = facts.remove(journal.id()).unwrap_or_default();
                    channels.push(&channels::ChannelPushInput {
                        event_kind: event.kind.as_str(),
                        journal: &journal,
                        scope,
                        chart: &chart,
                        capital_choice,
                        profit: profit.as_ref(),
                        capital: &capital,
                        facts: &facts_for_journal,
                    })?;
                }
                if let Some(profit) = &profit {
                    profit_projection.push(profit).map_err(calculation)?;
                }
                capital_projection.push(&capital).map_err(calculation)?;
            }
            query.after = page.next;
            if query.after.is_none() {
                break;
            }
            page = reader.report_page(&query)?;
        }
        check_cancelled(cancellation)?;
        Ok(LightningPnlReport {
            from,
            to,
            node: NodeYieldReport::try_new(
                profit_projection,
                capital_projection,
                Annualization::year_365_25_days(),
            )
            .map_err(calculation)?,
            channels: channels.map(channels::Channels::finish).transpose()?,
        })
    }
}

#[doc = "Starts the period's operating-profit and time-weighted capital projections."]
fn projections(
    from: Timestamp,
    to: Timestamp,
    coverage: ReportCoverage,
    tolerance: u64,
) -> Result<(ProfitProjector, TimeWeightedProjector), JournalReadError> {
    let profit = ProfitProjector::new(
        ProfitPeriod {
            start: from,
            end: to,
        },
        coverage.clone(),
    );
    let capital = TimeWeightedProjector::new(
        3,
        BalancePeriod {
            start: from,
            end: to,
        },
        (coverage.status() == clams_reports::ReportStatus::Complete)
            .then_some(Amount::from_msats(0)),
        coverage,
        tolerance,
    )
    .map_err(calculation)?;
    Ok((profit, capital))
}

#[doc = "Resolves omitted bounds from the connection's own first and last journals, never a clock."]
fn period(
    reader: &clams_storage_sqlite::SqliteJournalRead<'_>,
    request: LightningPnlRequest,
) -> Result<(Timestamp, Timestamp), JournalReadError> {
    if let (Some(from), Some(to)) = (request.from, request.to) {
        return Ok((from, to));
    }
    let clams_storage_sqlite::ActivitySpan { first, last } = reader
        .connection_activity_span(request.connection)?
        .ok_or_else(|| {
            invalid("the connection has no journals to bound the period; specify an explicit range")
        })?;
    let after_last = last
        .checked_add_nanos(1)
        .ok_or_else(|| invalid("the connection's last journal has no representable successor"))?;
    Ok((
        request.from.unwrap_or(first),
        request.to.unwrap_or(after_last),
    ))
}

fn invalid(message: &str) -> JournalReadError {
    StorageError::InvalidInput(message.into()).into()
}

fn calculation(error: impl std::error::Error + Send + Sync + 'static) -> JournalReadError {
    StorageError::InvalidInput(format!("calculating Lightning P&L: {error}")).into()
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), JournalReadError> {
    if cancellation.is_cancelled() {
        return Err(crate::ProjectionError::Cancelled { artifact: None }.into());
    }
    Ok(())
}

fn capital_tolerance_msat(
    read: &EngineRead<'_>,
    node: ConnectionId,
) -> Result<u64, JournalReadError> {
    let connection = read
        .connection(node)?
        .ok_or_else(|| invalid("Lightning P&L connection is not registered"))?;
    if !matches!(
        connection.kind,
        ConnectionKind::CoreLn
            | ConnectionKind::Lnd
            | ConnectionKind::Nwc
            | ConnectionKind::Phoenixd
    ) {
        return Err(invalid(
            "Lightning P&L requires a Core Lightning, LND, NWC or Phoenixd connection",
        ));
    }
    Ok(if connection.kind == ConnectionKind::Lnd {
        LND_CAPITAL_TOLERANCE_MSAT
    } else {
        0
    })
}

fn report_coverage(
    read: &EngineRead<'_>,
    scope: ProfitScope,
    from: Timestamp,
    to: Timestamp,
) -> Result<ReportCoverage, JournalReadError> {
    let source_name = read
        .connection_descriptor(scope.node)?
        .and_then(|descriptor| descriptor.configuration)
        .map_or_else(
            || scope.node.to_string(),
            |record| record.configuration.label,
        );
    let quoted_name = if source_name.contains(char::is_whitespace) {
        format!("'{source_name}'")
    } else {
        source_name.clone()
    };
    let mut issues = Vec::new();
    let mut input = match crate::projection::process::connection_coverage(read, scope.node)? {
        crate::JournalSourceCoverage::Complete => InputCoverage::Complete,
        crate::JournalSourceCoverage::Partial => {
            push_issue(
                &mut issues,
                &source_name,
                &format!(
                    "connection sync coverage is partial; earlier history may be missing (inspect with `clams connection get {quoted_name}`)"
                ),
            )?;
            InputCoverage::Partial
        }
        crate::JournalSourceCoverage::Unknown | crate::JournalSourceCoverage::None => {
            push_issue(
                &mut issues,
                &source_name,
                &format!(
                    "connection sync coverage is unknown; run `clams connection sync {quoted_name}` and `clams journals process`"
                ),
            )?;
            InputCoverage::Unknown
        }
    };
    let reader = read.view().open_journals(JournalReadLimits::default())?;
    if reader.has_lightning_issues(scope.node, scope.bitcoin_asset, from, to)? {
        input = InputCoverage::Partial;
        push_issue(
            &mut issues,
            &source_name,
            &format!(
                "open accounting issues affect this node in the selected period; run `clams journals issues list --connection {}`",
                scope.node
            ),
        )?;
    }
    Ok(ReportCoverage::new(input, issues))
}

fn push_issue(
    issues: &mut Vec<ReportIssue>,
    source: &str,
    detail: &str,
) -> Result<(), JournalReadError> {
    let issue =
        ReportIssue::try_new(source, ReportIssueKind::NeedsReview, detail).map_err(calculation)?;
    issues.push(issue);
    Ok(())
}

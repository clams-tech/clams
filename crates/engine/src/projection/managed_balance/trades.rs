#![doc = r" Plans the selected connector's exchange fills under the native managed-trade rules."]

use bitcoin::hex::DisplayHex as _;
use clams_journal::{JournalOrigin, apply_account_rules};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{UNIT_KIND_MANAGED_BALANCE, plugin_trade_unit};

use super::cancelled;
use crate::connection_policy::accounts::{chart_and_rules, managed_trade_rules};
use crate::projection::{CancellationToken, ProjectionError, PushJournal};
use crate::{Engine, EngineRead};

pub(super) fn plan(
    engine: &Engine,
    read: &EngineRead<'_>,
    connection: ConnectionId,
    sorter: &mut PushJournal<'_>,
    cancellation: &CancellationToken,
) -> Result<(), ProjectionError> {
    let mut rules = None;
    let mut after = None;
    let unit = plugin_trade_unit(connection);
    loop {
        cancelled(cancellation)?;
        let page = engine
            .store
            .plugin_trades_page(connection, after.as_deref())
            .map_err(ProjectionError::SourceStorage)?;
        let Some(last) = page.last() else {
            return Ok(());
        };
        after = Some(last.facts().source_id.clone());
        let rules = rules_for(read, connection, &mut rules)?;
        for trade in &page {
            let plan = trade.plan().map_err(ProjectionError::invalid_because(
                "a stored plugin trade cannot be planned",
            ))?;
            let journal = apply_account_rules(&plan, rules).map_err(
                ProjectionError::invalid_because("plugin trade journal mapping failed"),
            )?;
            let provider = trade.facts().source_id.as_bytes().to_lower_hex_string();
            let origin =
                JournalOrigin::new(format!("plugin-trade:{connection}:{provider}"), "trade")
                    .map_err(ProjectionError::invalid_because(
                        "invalid plugin trade journal origin",
                    ))?;
            sorter(
                journal.into_envelope(origin),
                Some((UNIT_KIND_MANAGED_BALANCE, unit.clone())),
            )?;
        }
    }
}

fn rules_for<'a>(
    read: &EngineRead<'_>,
    connection: ConnectionId,
    rules: &'a mut Option<clams_journal::rules::AccountRules>,
) -> Result<&'a clams_journal::rules::AccountRules, ProjectionError> {
    if let Some(rules) = rules {
        return Ok(rules);
    }
    let (chart, user) = chart_and_rules(read, connection)?;
    let compiled = managed_trade_rules(&chart, &[connection], user).map_err(
        ProjectionError::invalid_because(
            "plugin trade rules are invalid; check the chart and connection policy",
        ),
    )?;
    Ok(rules.insert(compiled))
}

#![doc = r" Plans the selected connector's exchange fills and BTC transfers under the native managed-trade rules, in the connection's exchange unit."]

use bitcoin::hex::DisplayHex as _;
use clams_journal::plugin::PluginId;
use clams_journal::{JournalEnvelope, JournalOrigin, JournalPlan, apply_account_rules};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::{UNIT_KIND_MANAGED_BALANCE, plugin_exchange_unit};

use super::cancelled;
use crate::connection_policy::accounts::{chart_and_rules, managed_trade_rules};
use crate::projection::{CancellationToken, DirectJournals, ProjectionError};
use crate::{Engine, EngineRead};

#[doc = r" Where one connection's exchange journals go, with the rules they are mapped under."]
struct Exchange<'a, 'r, 'd> {
    read: &'a EngineRead<'r>,
    connection: ConnectionId,
    plugin_id: PluginId,
    direct: &'a mut DirectJournals<'d>,
    rules: Option<clams_journal::rules::AccountRules>,
}

impl Exchange<'_, '_, '_> {
    fn push(
        &mut self,
        (plan, source_id): (JournalPlan, &str),
        (origin, kind): (&str, &str),
        link_key: Option<Vec<u8>>,
    ) -> Result<(), ProjectionError> {
        let rules = rules_for(self.read, self.connection, &mut self.rules)?;
        let journal = apply_account_rules(&plan, rules).map_err(
            ProjectionError::invalid_because("plugin exchange journal mapping failed"),
        )?;
        let provider = source_id.as_bytes().to_lower_hex_string();
        let origin = JournalOrigin::new(format!("{origin}:{}:{provider}", self.plugin_id), kind)
            .map_err(ProjectionError::invalid_because(
                "invalid plugin exchange journal origin",
            ))?;
        let journal: JournalEnvelope = journal.into_envelope(origin);
        self.direct.push_linked(
            journal,
            Some((
                UNIT_KIND_MANAGED_BALANCE,
                plugin_exchange_unit(self.connection),
            )),
            link_key,
        )
    }
}

#[doc = r" Plans every stored fill and transfer of `connection`; a transfer carries the link key of the"]
#[doc = r" on-chain transaction or Lightning payment that settled it."]
pub(super) fn plan(
    engine: &Engine,
    read: &EngineRead<'_>,
    connection: ConnectionId,
    direct: &mut DirectJournals<'_>,
    cancellation: &CancellationToken,
) -> Result<(), ProjectionError> {
    let plugin_id = read
        .view()
        .connection_plugin(connection)
        .map_err(ProjectionError::SourceStorage)?
        .ok_or_else(|| {
            ProjectionError::InvalidRequest("active plugin connection lacks its plugin id")
        })?;
    let mut exchange = Exchange {
        read,
        connection,
        plugin_id,
        direct,
        rules: None,
    };
    each_page(
        cancellation,
        |after| engine.store.plugin_trades_page(connection, after),
        |trade| trade.facts().source_id.as_str(),
        |trade| {
            let plan = trade.plan().map_err(ProjectionError::invalid_because(
                "a stored plugin trade cannot be planned",
            ))?;
            let source = (plan, trade.facts().source_id.as_str());
            exchange.push(source, ("plugin-trade", "trade"), None)
        },
    )?;
    each_page(
        cancellation,
        |after| engine.store.plugin_transfers_page(connection, after),
        |transfer| transfer.facts().source_id.as_str(),
        |transfer| {
            let plan = transfer.plan().map_err(ProjectionError::invalid_because(
                "a stored plugin transfer cannot be planned",
            ))?;
            let source = (plan, transfer.facts().source_id.as_str());
            exchange.push(
                source,
                ("plugin-transfer", "managed-transfer-endpoint"),
                transfer.link_key(),
            )
        },
    )
}

#[doc = r" Runs `each` over every row `page` reads, a bounded page at a time in provider id order."]
fn each_page<T>(
    cancellation: &CancellationToken,
    page: impl Fn(Option<&str>) -> Result<Vec<T>, clams_storage_sqlite::api::StorageError>,
    id: impl Fn(&T) -> &str,
    mut each: impl FnMut(&T) -> Result<(), ProjectionError>,
) -> Result<(), ProjectionError> {
    let mut after: Option<String> = None;
    loop {
        cancelled(cancellation)?;
        let rows = page(after.as_deref()).map_err(ProjectionError::SourceStorage)?;
        let Some(last) = rows.last() else {
            return Ok(());
        };
        after = Some(id(last).to_owned());
        for row in &rows {
            each(row)?;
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

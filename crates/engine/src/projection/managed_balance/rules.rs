#![doc = r" The active plugin connections and the account rules their managed-balance journals post with."]

use clams_core::{build_standard_managed_balance_rules, validate_account_references};
use clams_journal::rules::AccountRules;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::{ConnectionKind, ConnectionState, PageLimit};

use crate::connection_policy::accounts::{stored, user_rules};
use crate::{EngineRead, ProjectionError};

#[doc = r" Every active plugin connection, in identity order."]
pub(super) fn plugin_connections(
    read: &EngineRead<'_>,
) -> Result<Vec<ConnectionId>, ProjectionError> {
    let mut connections = Vec::new();
    let mut cursor = None;
    loop {
        let page = read
            .connection_descriptors(cursor.as_ref(), PageLimit::default())
            .map_err(ProjectionError::SourceStorage)?;
        connections.extend(
            page.items
                .iter()
                .filter(|descriptor| {
                    descriptor.connection.kind == ConnectionKind::Plugin
                        && descriptor.connection.state == ConnectionState::Active
                })
                .map(|descriptor| descriptor.connection.id),
        );
        cursor = page.next;
        if cursor.is_none() {
            connections.sort_unstable();
            return Ok(connections);
        }
    }
}

#[doc = r" The standard managed-balance rules of `connections` with each one's unknown-counterparty accounts."]
pub(super) fn account_rules(
    read: &EngineRead<'_>,
    connections: &[ConnectionId],
) -> Result<AccountRules, ProjectionError> {
    let chart = crate::chart_edit::read_chart(read).map_err(ProjectionError::SourceStorage)?;
    let mut policies = Vec::with_capacity(connections.len());
    for connection in connections {
        if let Some(accounts) = stored(read, *connection).map_err(ProjectionError::SourceStorage)? {
            policies.push((*connection, accounts));
        }
    }
    let user = user_rules(
        policies
            .iter()
            .map(|(connection, accounts)| (*connection, accounts)),
    )
    .map_err(ProjectionError::invalid_because(
        "connection policy unknown-counterparty accounts are invalid; set the policy again",
    ))?;
    let invalid = ProjectionError::invalid_because(
        "managed-balance account rules are invalid; check the connection policies and chart",
    );
    let defaults = build_standard_managed_balance_rules(&chart, connections).map_err(invalid)?;
    let rules = AccountRules::try_new(defaults, user, connections).map_err(
        ProjectionError::invalid_because(
            "managed-balance account rules are invalid; check the connection policies and chart",
        ),
    )?;
    validate_account_references(&chart, &rules).map_err(ProjectionError::invalid_because(
        "managed-balance account rules name accounts outside the chart; check the connection policies",
    ))?;
    Ok(rules)
}

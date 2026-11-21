#![doc = "Chart accounts a connection books unknown receipts and sends to: validation and user rules."]

use clams_chart::{AccountKind, ChartOfAccounts};
use clams_core::{
    StandardRulesError, build_standard_managed_trade_rules, validate_account_references,
};
use clams_journal::rules::{AccountMapping, AccountRule, AccountRules, RuleConfig, RulesError};
use clams_journal::{
    ActivityKind, BitcoinActivityKind, ChannelActivityKind, LightningActivityKind,
    LiquidActivityKind, ManagedActivityKind,
};
use clams_ledger::{AccountId, ConnectionId};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::connection_policy::UnknownCounterpartyAccounts;

fn parse(side: &str, text: &str) -> Result<AccountId, String> {
    text.parse().map_err(|error| {
        format!("the unknown-counterparty {side} account `{text}` is not an account UUID ({error}); name a chart account by its UUID")
    })
}

fn require(
    chart: &ChartOfAccounts,
    (side, text): (&str, &str),
    kind: AccountKind,
) -> Result<(), String> {
    let id = parse(side, text)?;
    let account = chart.get(id).ok_or_else(|| {
        format!("the unknown-counterparty {side} account {id} is not an active account of the chart; add it with `chart account add` or name another account")
    })?;
    if account.kind() != kind {
        return Err(format!(
            "the unknown-counterparty {side} account {id} is of kind {}, but {side} need an account of kind {}; name an account of kind {}",
            account.kind().as_str(),
            kind.as_str(),
            kind.as_str()
        ));
    }
    Ok(())
}

#[doc = "Checks that each named account is an active chart account of the right kind: income for receipts, expense for sends."]
pub(super) fn validate(
    chart: &ChartOfAccounts,
    accounts: &UnknownCounterpartyAccounts,
) -> Result<(), StorageError> {
    let checks = [
        accounts
            .receipts
            .as_deref()
            .map(|text| (("receipts", text), AccountKind::Income)),
        accounts
            .sends
            .as_deref()
            .map(|text| (("sends", text), AccountKind::Expense)),
    ];
    for (named, kind) in checks.into_iter().flatten() {
        require(chart, named, kind).map_err(StorageError::InvalidInput)?;
    }
    Ok(())
}

fn rule(activity: ActivityKind, connection: ConnectionId, mapping: &AccountMapping) -> AccountRule {
    AccountRule {
        activity,
        wallet: Some(connection),
        mapping: *mapping,
    }
}

#[doc = "The user rules that send each connection's unknown receipts and sends to its chosen accounts."]
#[doc = ""]
#[doc = "Covers on-chain, Liquid and managed receipts and sends, Lightning receipts and payments and"]
#[doc = "channel pushes. Fails"]
#[doc = "when a stored account is not a UUID or the rules are invalid."]
pub(crate) fn user_rules<'a>(
    entries: impl IntoIterator<Item = (ConnectionId, &'a UnknownCounterpartyAccounts)>,
) -> Result<RuleConfig, String> {
    let mut rules = Vec::new();
    for (connection, accounts) in entries {
        let receipts = accounts
            .receipts
            .as_deref()
            .map(|text| parse("receipts", text))
            .transpose()?;
        let sends = accounts
            .sends
            .as_deref()
            .map(|text| parse("sends", text))
            .transpose()?;
        let counterparty = |account| AccountMapping {
            counterparty_account: account,
            ..AccountMapping::default()
        };
        if receipts.is_some() {
            rules.push(rule(
                ActivityKind::Bitcoin(BitcoinActivityKind::Receive),
                connection,
                &counterparty(receipts),
            ));
            rules.push(rule(
                ActivityKind::Lightning(LightningActivityKind::Receive),
                connection,
                &counterparty(receipts),
            ));
            rules.push(rule(
                ActivityKind::Liquid(LiquidActivityKind::Receive),
                connection,
                &counterparty(receipts),
            ));
            rules.push(rule(
                ActivityKind::Managed(ManagedActivityKind::Receive),
                connection,
                &counterparty(receipts),
            ));
        }
        if sends.is_some() {
            rules.push(rule(
                ActivityKind::Bitcoin(BitcoinActivityKind::Send),
                connection,
                &counterparty(sends),
            ));
            rules.push(rule(
                ActivityKind::Lightning(LightningActivityKind::Send),
                connection,
                &counterparty(sends),
            ));
            rules.push(rule(
                ActivityKind::Liquid(LiquidActivityKind::Send),
                connection,
                &counterparty(sends),
            ));
            rules.push(rule(
                ActivityKind::Managed(ManagedActivityKind::Send),
                connection,
                &counterparty(sends),
            ));
        }
        if receipts.is_some() || sends.is_some() {
            rules.push(rule(
                ActivityKind::Channel(ChannelActivityKind::Push),
                connection,
                &AccountMapping {
                    counterparty_account: sends,
                    received_push_account: receipts,
                    ..AccountMapping::default()
                },
            ));
        }
    }
    RuleConfig::try_new(rules).map_err(|error: RulesError| error.to_string())
}

#[doc = "The accounts a connection's stored policy names for unknown receipts and sends, if any."]
pub(crate) fn stored(
    read: &crate::EngineRead<'_>,
    connection: ConnectionId,
) -> Result<Option<UnknownCounterpartyAccounts>, StorageError> {
    Ok(read
        .connection_policy(connection)?
        .and_then(|stored| stored.policy.unknown_counterparties))
}

#[doc = "The processing chart and the user rules of one connection's unknown-counterparty accounts."]
pub(crate) fn chart_and_rules(
    read: &crate::EngineRead<'_>,
    connection: ConnectionId,
) -> Result<(ChartOfAccounts, RuleConfig), crate::ProjectionError> {
    let chart =
        crate::chart_edit::read_chart(read).map_err(crate::ProjectionError::SourceStorage)?;
    let accounts = stored(read, connection).map_err(crate::ProjectionError::SourceStorage)?;
    let rules = user_rules(accounts.as_ref().map(|accounts| (connection, accounts))).map_err(
        crate::ProjectionError::invalid_because(
            "connection policy unknown-counterparty accounts are invalid; set the policy again",
        ),
    )?;
    Ok((chart, rules))
}

#[doc = r" Compiles the same managed trade rules for statement imports and API fills."]
#[doc = r" # Errors"]
#[doc = r" Rejects invalid defaults, overrides or references outside the chart."]
pub(crate) fn managed_trade_rules(
    chart: &ChartOfAccounts,
    wallets: &[ConnectionId],
    user: RuleConfig,
) -> Result<AccountRules, StandardRulesError> {
    let defaults = build_standard_managed_trade_rules(chart, wallets)?;
    let rules = AccountRules::try_new(defaults, user, wallets)?;
    validate_account_references(chart, &rules)?;
    Ok(rules)
}

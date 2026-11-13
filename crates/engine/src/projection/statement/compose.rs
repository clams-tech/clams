#![doc = "Compiles a statement policy's account rules once for every event of an archive."]

use super::Policy;
use crate::projection::ProjectionError;
use clams_chart::ChartOfAccounts;
use clams_core::{
    StandardRulesError, build_standard_lightning_rules, build_standard_managed_trade_rules,
    validate_account_references,
};
use clams_journal::rules::RuleConfig;
use clams_journal::statement::{StatementDisposition, StatementEvent};
use clams_journal::{
    JournalEnvelope, JournalOrigin, JournalPlan, apply_account_rules, rules::AccountRules,
    transfer::TransferEndpoint,
};
use clams_ledger::ConnectionId;

const fn invalid(message: &'static str) -> ProjectionError {
    ProjectionError::InvalidRequest(message)
}

#[doc = r" A statement policy with its account rules compiled once for every event of one archive."]
pub(super) struct Composition {
    policy: Policy,
    rules: AccountRules,
}

impl Composition {
    pub(super) fn new(
        policy: Policy,
        chart: &ChartOfAccounts,
        user: RuleConfig,
    ) -> Result<Self, ProjectionError> {
        let rules = account_rules(&policy, chart, user)?;
        Ok(Self { policy, rules })
    }

    #[doc = r" The journal an endpoint or trade event plans, or `None` for a review disposition."]
    pub(super) fn plan(
        &self,
        event: &StatementEvent,
    ) -> Result<Option<JournalEnvelope>, ProjectionError> {
        if matches!(
            event.disposition,
            StatementDisposition::Review { .. } | StatementDisposition::Unavailable { .. }
        ) {
            return Ok(None);
        }
        let (plan, kind) = match &self.policy {
            Policy::River(policy) => river(policy, &event.disposition)?,
            Policy::Phoenix(policy) => phoenix(policy, &event.disposition)?,
            Policy::Custom(policy) => custom(policy, &event.disposition)?,
        };
        let origin = JournalOrigin::new(event.id.as_str(), kind).map_err(
            ProjectionError::invalid_because("invalid statement journal origin"),
        )?;
        Ok(Some(
            apply_account_rules(&plan, &self.rules)
                .map_err(ProjectionError::invalid_because(
                    "statement journal mapping failed",
                ))?
                .into_envelope(origin),
        ))
    }
}

fn account_rules(
    policy: &Policy,
    chart: &ChartOfAccounts,
    user: RuleConfig,
) -> Result<AccountRules, ProjectionError> {
    let wallets = [policy.wallet()];
    match policy {
        Policy::Phoenix(_) => build_standard_lightning_rules(chart, &wallets, user),
        Policy::River(_) | Policy::Custom(_) => managed_trade_rules(chart, &wallets, user),
    }
    .map_err(ProjectionError::invalid_because(
        "statement account rules are invalid; check the connection policy and chart",
    ))
}

fn managed_trade_rules(
    chart: &ChartOfAccounts,
    wallets: &[ConnectionId],
    user: RuleConfig,
) -> Result<AccountRules, StandardRulesError> {
    let defaults = build_standard_managed_trade_rules(chart, wallets)?;
    let rules = AccountRules::try_new(defaults, user, wallets)?;
    validate_account_references(chart, &rules)?;
    Ok(rules)
}

struct TradeFamily {
    managed_endpoint: &'static str,
    movement: &'static str,
    trade_wallet: &'static str,
    trade: &'static str,
    differs: &'static str,
    other_family: &'static str,
}

const RIVER: TradeFamily = TradeFamily {
    managed_endpoint: "invalid River managed endpoint",
    movement: "invalid River managed movement",
    trade_wallet: "invalid River trade wallet",
    trade: "invalid River trade",
    differs: "River trade differs from retained policy",
    other_family: "River disposition belongs to another statement family",
};

const CUSTOM: TradeFamily = TradeFamily {
    managed_endpoint: "invalid Custom managed endpoint",
    movement: "invalid Custom managed movement",
    trade_wallet: "invalid Custom trade wallet",
    trade: "invalid Custom trade",
    differs: "Custom trade differs from retained policy",
    other_family: "Custom disposition belongs to another statement family",
};

fn river(
    policy: &crate::RiverStatementPolicy,
    disposition: &StatementDisposition,
) -> Result<(JournalPlan, &'static str), ProjectionError> {
    trade_family(
        &RIVER,
        policy.context.owned_connection,
        policy.context.bitcoin_asset,
        disposition,
    )
}

fn custom(
    policy: &crate::CustomStatementPolicy,
    disposition: &StatementDisposition,
) -> Result<(JournalPlan, &'static str), ProjectionError> {
    trade_family(
        &CUSTOM,
        policy.context.owned_connection,
        policy.context.bitcoin_asset,
        disposition,
    )
}

fn trade_family(
    family: &TradeFamily,
    owned_connection: clams_ledger::ConnectionId,
    bitcoin_asset: clams_ledger::AssetId,
    disposition: &StatementDisposition,
) -> Result<(JournalPlan, &'static str), ProjectionError> {
    match disposition {
        StatementDisposition::Endpoint(TransferEndpoint::Managed(endpoint)) => {
            require_endpoint(
                endpoint.wallet(),
                endpoint.asset(),
                owned_connection,
                bitcoin_asset,
            )?;
            Ok((
                endpoint
                    .plan()
                    .map_err(ProjectionError::invalid_because(family.managed_endpoint))?,
                "managed-transfer-endpoint",
            ))
        }
        StatementDisposition::Trade(trade) => {
            if trade
                .wallet()
                .map_err(ProjectionError::invalid_because(family.trade_wallet))?
                != owned_connection
            {
                return Err(invalid(family.differs));
            }
            Ok((
                trade
                    .plan()
                    .map_err(ProjectionError::invalid_because(family.trade))?,
                "trade",
            ))
        }
        StatementDisposition::Movement(movement) => {
            if movement
                .wallet()
                .map_err(ProjectionError::invalid_because(family.trade_wallet))?
                != owned_connection
            {
                return Err(invalid(family.differs));
            }
            Ok((
                movement
                    .plan()
                    .map_err(ProjectionError::invalid_because(family.movement))?,
                "managed-movement",
            ))
        }
        StatementDisposition::Endpoint(TransferEndpoint::Lightning(_))
        | StatementDisposition::Review { .. }
        | StatementDisposition::Unavailable { .. } => Err(invalid(family.other_family)),
    }
}

fn phoenix(
    policy: &crate::PhoenixStatementPolicy,
    disposition: &StatementDisposition,
) -> Result<(JournalPlan, &'static str), ProjectionError> {
    match disposition {
        StatementDisposition::Endpoint(TransferEndpoint::Lightning(endpoint)) => {
            require_endpoint(
                endpoint.wallet(),
                endpoint.asset(),
                policy.context.owned_connection,
                policy.context.bitcoin_asset,
            )?;
            Ok((
                endpoint.plan().map_err(ProjectionError::invalid_because(
                    "invalid Phoenix Lightning endpoint",
                ))?,
                "lightning-transfer-endpoint",
            ))
        }
        StatementDisposition::Endpoint(TransferEndpoint::Managed(_))
        | StatementDisposition::Trade(_)
        | StatementDisposition::Movement(_)
        | StatementDisposition::Review { .. }
        | StatementDisposition::Unavailable { .. } => Err(invalid(
            "Phoenix disposition belongs to another statement family",
        )),
    }
}

fn require_endpoint<E1, E2>(
    wallet: Result<clams_ledger::ConnectionId, E1>,
    asset: Result<clams_ledger::AssetId, E2>,
    expected_wallet: clams_ledger::ConnectionId,
    expected_asset: clams_ledger::AssetId,
) -> Result<(), ProjectionError>
where
    E1: std::error::Error + Send + Sync + 'static,
    E2: std::error::Error + Send + Sync + 'static,
{
    if wallet.map_err(ProjectionError::invalid_because("invalid statement wallet"))?
        != expected_wallet
        || asset.map_err(ProjectionError::invalid_because("invalid statement asset"))?
            != expected_asset
    {
        return Err(invalid("statement endpoint differs from retained policy"));
    }
    Ok(())
}

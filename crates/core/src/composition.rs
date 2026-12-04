#![doc = "Standard account composition for building default rule sets from wallets."]
use clams_chart::{
    AssetAccount, ChartOfAccounts, ExpenseAccount, IncomeAccount, LiabilityAccount,
    StandardAccount, StandardAccountError, validate_standard_accounts,
};
use clams_journal::rules::{AccountRules, RuleConfig, RulesError};
use clams_ledger::{AccountId, ConnectionId};
use std::collections::BTreeSet;
use thiserror::Error;

pub use clams_chart::{MissingStandardAccountError, StandardAccountDefinitionError};

#[doc = r" An account mapping refers to an account outside the supplied chart snapshot."]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("account rules reference account {account_id}, which is absent from the chart")]
pub struct AccountReferenceError {
    #[doc = r" The first missing account in ascending identifier order."]
    pub account_id: AccountId,
}

#[doc = r" Failure to compose standard account policy with user account rules."]
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum StandardRulesError {
    #[doc = r" The generated defaults, user rules, or known wallet collection is invalid."]
    #[error(transparent)]
    Rules(#[from] RulesError),
    #[doc = r" A user-supplied mapping refers outside the chart snapshot."]
    #[error(transparent)]
    AccountReference(#[from] AccountReferenceError),
    #[doc = r" A fixed account required by the selected standard policy is absent."]
    #[error(transparent)]
    MissingStandardAccount(#[from] MissingStandardAccountError),
    #[doc = r" A fixed standard account has been assigned different semantics."]
    #[error(transparent)]
    StandardAccountDefinition(#[from] StandardAccountDefinitionError),
    #[doc = r" Another standard account policy failure."]
    #[error(transparent)]
    StandardAccount(StandardAccountError),
}

impl From<StandardAccountError> for StandardRulesError {
    fn from(error: StandardAccountError) -> Self {
        match error {
            StandardAccountError::Missing(error) => Self::MissingStandardAccount(error),
            StandardAccountError::Definition(error) => Self::StandardAccountDefinition(error),
            other => Self::StandardAccount(other),
        }
    }
}

#[doc = r" Connection roles enabled by the combined standard account policy."]
#[doc = r""]
#[doc = r" The same connection may occur in several slices because custody location,"]
#[doc = r" Lightning location, and channel-claim identity are independent roles."]
#[doc = r" Duplicates within one slice are rejected by the corresponding journal rule"]
#[doc = r" generator."]
#[derive(Debug, Clone, Copy)]
pub struct StandardRuleConnections<'a> {
    #[doc = r" Connections whose Bitcoin postings use the shared on-chain account."]
    pub on_chain: &'a [ConnectionId],
    #[doc = r" Connections whose off-chain postings use the shared Lightning account."]
    pub lightning: &'a [ConnectionId],
    #[doc = r" Connections whose channel balances use the shared channel-claim account."]
    pub channel_claims: &'a [ConnectionId],
}

const STANDARD_BITCOIN_ACCOUNTS: [StandardAccount; 7] = [
    StandardAccount::Asset(AssetAccount::OnChain),
    StandardAccount::Asset(AssetAccount::InternalTransferClearing),
    StandardAccount::Income(IncomeAccount::UncategorizedIncome),
    StandardAccount::Income(IncomeAccount::MiningIncome),
    StandardAccount::Expense(ExpenseAccount::OnChainFees),
    StandardAccount::Expense(ExpenseAccount::BurnsAndLosses),
    StandardAccount::Expense(ExpenseAccount::UncategorizedExpense),
];

const STANDARD_LIGHTNING_ACCOUNTS: [StandardAccount; 9] = [
    StandardAccount::Asset(AssetAccount::Lightning),
    StandardAccount::Asset(AssetAccount::InternalTransferClearing),
    StandardAccount::Income(IncomeAccount::RoutingIncome),
    StandardAccount::Income(IncomeAccount::Tips),
    StandardAccount::Income(IncomeAccount::UncategorizedIncome),
    StandardAccount::Expense(ExpenseAccount::LightningFees),
    StandardAccount::Expense(ExpenseAccount::OnChainFees),
    StandardAccount::Expense(ExpenseAccount::LiquidityFees),
    StandardAccount::Expense(ExpenseAccount::UncategorizedExpense),
];

const STANDARD_CHANNEL_ACCOUNTS: [StandardAccount; 12] = [
    StandardAccount::Asset(AssetAccount::ChannelClaims),
    StandardAccount::Asset(AssetAccount::ChannelCloseClearing),
    StandardAccount::Liability(LiabilityAccount::CounterpartyClearing),
    StandardAccount::Income(IncomeAccount::PenaltyIncome),
    StandardAccount::Expense(ExpenseAccount::OnChainFees),
    StandardAccount::Expense(ExpenseAccount::PenaltyFees),
    StandardAccount::Expense(ExpenseAccount::ChannelCloseCosts),
    StandardAccount::Expense(ExpenseAccount::LiquidityFees),
    StandardAccount::Expense(ExpenseAccount::Losses),
    StandardAccount::Expense(ExpenseAccount::BurnsAndLosses),
    StandardAccount::Income(IncomeAccount::UncategorizedIncome),
    StandardAccount::Expense(ExpenseAccount::UncategorizedExpense),
];

#[doc = r" Composes standard Bitcoin defaults with caller-supplied user rules."]
#[doc = r""]
#[doc = r" Every wallet selects the same standard on-chain asset account. Wallet"]
#[doc = r" identity remains on ledger postings as a connection dimension. Receive and"]
#[doc = r" send activity classified as external within the supplied ownership scope"]
#[doc = r" uses uncategorized income and expense accounts. Mining rewards use their own"]
#[doc = r" income selector. User rules can replace each application policy, including"]
#[doc = r" with liability accounts for custodial receipts."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`StandardRulesError::Rules`] when wallet or rule selectors are"]
#[doc = r" invalid, or [`StandardRulesError::AccountReference`] when a user rule refers"]
#[doc = r" to an account outside `chart`."]
#[doc = r" Returns [`StandardRulesError::MissingStandardAccount`] when a required fixed"]
#[doc = r" standard account is absent."]
#[doc = r" Returns [`StandardRulesError::StandardAccountDefinition`] when a fixed"]
#[doc = r" standard account ID exists with a different key, kind, or normal balance."]
pub fn build_standard_bitcoin_rules(
    chart: &ChartOfAccounts,
    wallets: &[ConnectionId],
    user: RuleConfig,
) -> Result<AccountRules, StandardRulesError> {
    validate_wallet_count(wallets.len())?;
    let defaults = bitcoin_defaults(wallets)?;
    let rules = AccountRules::try_new(defaults, user, wallets)?;
    validate_standard_accounts(chart, &STANDARD_BITCOIN_ACCOUNTS)?;
    validate_account_references(chart, &rules)?;
    Ok(rules)
}

#[doc = r" Composes the standard Lightning policy with caller-supplied user rules."]
#[doc = r""]
#[doc = r" Each supplied connection maps to the shared Lightning asset account."]
#[doc = r" Receipt and send activity classified as external within the supplied"]
#[doc = r" ownership scope maps to uncategorized income and expense. Invoice excess"]
#[doc = r" maps to tips, and protocol-specific fees and routing income retain distinct"]
#[doc = r" standard accounts. Economic classification remains user-overridable."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`StandardRulesError`] for invalid rules or wallets, missing or"]
#[doc = r" redefined standard accounts, or user references outside `chart`."]
pub fn build_standard_lightning_rules(
    chart: &ChartOfAccounts,
    wallets: &[ConnectionId],
    user: RuleConfig,
) -> Result<AccountRules, StandardRulesError> {
    validate_wallet_count(wallets.len())?;
    let defaults = lightning_defaults(wallets)?;
    let rules = AccountRules::try_new(defaults, user, wallets)?;
    validate_standard_accounts(chart, &STANDARD_LIGHTNING_ACCOUNTS)?;
    validate_account_references(chart, &rules)?;
    Ok(rules)
}

#[doc = r" Composes standard channel-lifecycle policy with caller-supplied user rules."]
#[doc = r""]
#[doc = r" Supplied connections receive the shared channel-claim account. Penalty"]
#[doc = r" proceeds and their transaction fees use distinct income and expense"]
#[doc = r" accounts; ordinary channel miner fees remain on-chain fees. These"]
#[doc = r" channel-only rules do not supply on-chain or Lightning wallet roles. Use"]
#[doc = r" [`build_standard_rules`] for full channel plans and name each connection in"]
#[doc = r" every custody role required by its evidence."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`StandardRulesError`] for invalid rules or connections, missing or"]
#[doc = r" redefined standard accounts, or user references outside `chart`."]
pub fn build_standard_channel_rules(
    chart: &ChartOfAccounts,
    channel_connections: &[ConnectionId],
    user: RuleConfig,
) -> Result<AccountRules, StandardRulesError> {
    validate_wallet_count(channel_connections.len())?;
    let defaults = channel_defaults(channel_connections)?;
    let rules = AccountRules::try_new(defaults, user, channel_connections)?;
    validate_standard_accounts(chart, &STANDARD_CHANNEL_ACCOUNTS)?;
    validate_account_references(chart, &rules)?;
    Ok(rules)
}

#[doc = r" Composes Bitcoin, Lightning, and channel policies into one usable rule set."]
#[doc = r""]
#[doc = r" Cross-domain connection overlap is expected and merges disjoint wallet"]
#[doc = r" roles. The deduplicated union becomes the known-wallet set, allowing a"]
#[doc = r" channel plan to resolve independently identified on-chain, Lightning, and"]
#[doc = r" channel-claim connections without creating per-wallet ledger accounts."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`StandardRulesError`] for invalid or excessive connection sets,"]
#[doc = r" conflicting generated selectors, invalid user rules, missing or redefined"]
#[doc = r" standard accounts, or user references outside `chart`."]
pub fn build_standard_rules(
    chart: &ChartOfAccounts,
    connections: StandardRuleConnections<'_>,
    user: RuleConfig,
) -> Result<AccountRules, StandardRulesError> {
    validate_wallet_count(connections.on_chain.len())?;
    validate_wallet_count(connections.lightning.len())?;
    validate_wallet_count(connections.channel_claims.len())?;

    let known_wallets = connections
        .on_chain
        .iter()
        .chain(connections.lightning)
        .chain(connections.channel_claims)
        .copied()
        .collect::<BTreeSet<_>>();
    validate_wallet_count(known_wallets.len())?;
    let known_wallets = known_wallets.into_iter().collect::<Vec<_>>();

    let on_chain = bitcoin_defaults(connections.on_chain)?;
    let lightning = lightning_defaults(connections.lightning)?;
    let channels = channel_defaults(connections.channel_claims)?;
    let defaults = RuleConfig::combine(&[on_chain, lightning, channels])?;
    let rules = AccountRules::try_new(defaults, user, &known_wallets)?;
    for accounts in [
        &STANDARD_BITCOIN_ACCOUNTS[..],
        &STANDARD_LIGHTNING_ACCOUNTS[..],
        &STANDARD_CHANNEL_ACCOUNTS[..],
    ] {
        validate_standard_accounts(chart, accounts)?;
    }
    validate_account_references(chart, &rules)?;
    Ok(rules)
}

mod defaults;
use defaults::{bitcoin_defaults, channel_defaults, lightning_defaults, validate_wallet_count};
mod managed;
pub use managed::{build_standard_managed_balance_rules, build_standard_managed_trade_rules};
mod liquid;
pub use liquid::build_standard_liquid_rules;
mod validation;
pub use validation::validate_account_references;

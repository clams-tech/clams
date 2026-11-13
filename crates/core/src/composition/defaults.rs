#![doc = "Default rule construction for standard Bitcoin, Lightning and channel wallets."]
use super::StandardRulesError;
use clams_chart::{AssetAccount, ExpenseAccount, IncomeAccount, LiabilityAccount, StandardAccount};
use clams_journal::rules::{
    BitcoinDefaults, ChannelDefaults, LightningDefaults, MAX_WALLETS, RuleConfig, RulesError,
    WalletAccounts,
};
use clams_ledger::{AccountId, ConnectionId};

pub(super) fn validate_wallet_count(actual: usize) -> Result<(), StandardRulesError> {
    if actual > MAX_WALLETS {
        return Err(RulesError::TooManyWallets {
            actual,
            maximum: MAX_WALLETS,
        }
        .into());
    }
    Ok(())
}

fn uncategorized_income() -> AccountId {
    StandardAccount::Income(IncomeAccount::UncategorizedIncome).id()
}

fn uncategorized_expense() -> AccountId {
    StandardAccount::Expense(ExpenseAccount::UncategorizedExpense).id()
}

fn internal_transfer() -> AccountId {
    StandardAccount::Asset(AssetAccount::InternalTransferClearing).id()
}

fn liquidity_fees() -> AccountId {
    StandardAccount::Expense(ExpenseAccount::LiquidityFees).id()
}

fn wallet_accounts(
    wallets: &[ConnectionId],
    assign: fn(&mut WalletAccounts),
) -> Vec<WalletAccounts> {
    wallets
        .iter()
        .copied()
        .map(|wallet| {
            let mut accounts = WalletAccounts {
                wallet,
                wallet_asset_account: None,
                lightning_asset_account: None,
                managed_asset_account: None,
                liquid_asset_account: None,
                channel_claim_account: None,
            };
            assign(&mut accounts);
            accounts
        })
        .collect()
}

pub(super) fn bitcoin_defaults(wallets: &[ConnectionId]) -> Result<RuleConfig, RulesError> {
    let wallet_accounts = wallet_accounts(wallets, |accounts| {
        accounts.wallet_asset_account = Some(StandardAccount::Asset(AssetAccount::OnChain).id());
    });
    RuleConfig::defaults(
        BitcoinDefaults {
            receive_counterparty: uncategorized_income(),
            send_counterparty: uncategorized_expense(),
            mining_reward: StandardAccount::Income(IncomeAccount::MiningIncome).id(),
            fee: StandardAccount::Expense(ExpenseAccount::OnChainFees).id(),
            internal_transfer: internal_transfer(),
            burn: StandardAccount::Expense(ExpenseAccount::BurnsAndLosses).id(),
        },
        &wallet_accounts,
    )
}

pub(super) fn lightning_defaults(wallets: &[ConnectionId]) -> Result<RuleConfig, RulesError> {
    let wallet_accounts = wallet_accounts(wallets, |accounts| {
        accounts.lightning_asset_account =
            Some(StandardAccount::Asset(AssetAccount::Lightning).id());
    });
    RuleConfig::lightning_defaults(
        LightningDefaults {
            receive_counterparty: uncategorized_income(),
            send_counterparty: uncategorized_expense(),
            fee: StandardAccount::Expense(ExpenseAccount::LightningFees).id(),
            on_chain_fee: StandardAccount::Expense(ExpenseAccount::OnChainFees).id(),
            routing_income: StandardAccount::Income(IncomeAccount::RoutingIncome).id(),
            overpayment: StandardAccount::Income(IncomeAccount::Tips).id(),
            internal_transfer: internal_transfer(),
            liquidity_fee: liquidity_fees(),
        },
        &wallet_accounts,
    )
}

pub(super) fn channel_defaults(connections: &[ConnectionId]) -> Result<RuleConfig, RulesError> {
    let channel_accounts = wallet_accounts(connections, |accounts| {
        accounts.channel_claim_account =
            Some(StandardAccount::Asset(AssetAccount::ChannelClaims).id());
    });
    RuleConfig::channel_defaults(
        ChannelDefaults {
            close_clearing: StandardAccount::Asset(AssetAccount::ChannelCloseClearing).id(),
            counterparty_clearing: StandardAccount::Liability(
                LiabilityAccount::CounterpartyClearing,
            )
            .id(),
            sent_push: uncategorized_expense(),
            penalty_income: StandardAccount::Income(IncomeAccount::PenaltyIncome).id(),
            fee: StandardAccount::Expense(ExpenseAccount::OnChainFees).id(),
            close_cost: StandardAccount::Expense(ExpenseAccount::ChannelCloseCosts).id(),
            penalty_fee: StandardAccount::Expense(ExpenseAccount::PenaltyFees).id(),
            penalty_loss: StandardAccount::Expense(ExpenseAccount::Losses).id(),
            liquidity_fee: liquidity_fees(),
            received_push: uncategorized_income(),
            burn: StandardAccount::Expense(ExpenseAccount::BurnsAndLosses).id(),
        },
        &channel_accounts,
    )
}

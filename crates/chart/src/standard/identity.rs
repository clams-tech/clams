#![doc = r" Identities, keys and labels of the standard accounts."]

use super::StandardAccount::{self, Asset, Equity, Expense, Income, Liability};
use super::accounts::{
    AssetAccount, EquityAccount, ExpenseAccount, IncomeAccount, LiabilityAccount,
};

impl StandardAccount {
    #[doc = r" Every account in version 1, in declaration order: the five roots, then each"]
    #[doc = r" family's remaining accounts."]
    pub const ALL: [Self; 39] = [
        Asset(AssetAccount::Root),
        Liability(LiabilityAccount::Root),
        Equity(EquityAccount::Root),
        Income(IncomeAccount::Root),
        Expense(ExpenseAccount::Root),
        Asset(AssetAccount::OnChain),
        Asset(AssetAccount::Lightning),
        Asset(AssetAccount::Liquid),
        Asset(AssetAccount::ManagedCustody),
        Asset(AssetAccount::Cash),
        Asset(AssetAccount::ChannelClaims),
        Asset(AssetAccount::AssetClearing),
        Asset(AssetAccount::InternalTransferClearing),
        Asset(AssetAccount::ChannelCloseClearing),
        Liability(LiabilityAccount::CreditCards),
        Liability(LiabilityAccount::LiabilityClearing),
        Liability(LiabilityAccount::CounterpartyClearing),
        Liability(LiabilityAccount::OverpaymentClearing),
        Equity(EquityAccount::RetainedEarnings),
        Equity(EquityAccount::CurrencyTrading),
        Income(IncomeAccount::RoutingIncome),
        Income(IncomeAccount::PenaltyIncome),
        Income(IncomeAccount::Tips),
        Income(IncomeAccount::UncategorizedIncome),
        Income(IncomeAccount::InterestIncome),
        Income(IncomeAccount::MiningIncome),
        Expense(ExpenseAccount::Fees),
        Expense(ExpenseAccount::OnChainFees),
        Expense(ExpenseAccount::PenaltyFees),
        Expense(ExpenseAccount::ChannelCloseCosts),
        Expense(ExpenseAccount::LightningFees),
        Expense(ExpenseAccount::ManagedFees),
        Expense(ExpenseAccount::LiquidFees),
        Expense(ExpenseAccount::TradeFees),
        Expense(ExpenseAccount::PegFees),
        Expense(ExpenseAccount::LiquidityFees),
        Expense(ExpenseAccount::Losses),
        Expense(ExpenseAccount::BurnsAndLosses),
        Expense(ExpenseAccount::UncategorizedExpense),
    ];

    #[doc = r" Returns the stable machine-readable semantic key."]
    #[must_use]
    pub const fn key(self) -> &'static str {
        self.names().0
    }

    #[doc = r" Returns the human-readable default label."]
    #[must_use]
    pub const fn label(self) -> &'static str {
        self.names().1
    }

    pub(super) const fn id_value(self) -> u128 {
        self.id_number()
    }

    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Asset(account) => account.names(),
            Self::Liability(account) => account.names(),
            Self::Equity(account) => account.names(),
            Self::Income(account) => account.names(),
            Self::Expense(account) => account.names(),
        }
    }

    const fn id_number(self) -> u128 {
        match self {
            Self::Asset(account) => account.id_number(),
            Self::Liability(account) => account.id_number(),
            Self::Equity(account) => account.id_number(),
            Self::Income(account) => account.id_number(),
            Self::Expense(account) => account.id_number(),
        }
    }
}

impl AssetAccount {
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Root => ("assets", "Assets"),
            Self::OnChain => ("assets.on_chain", "On-chain"),
            Self::Lightning => ("assets.lightning", "Lightning"),
            Self::Liquid => ("assets.liquid", "Liquid"),
            Self::ManagedCustody => ("assets.managed_custody", "Managed Custody"),
            Self::Cash => ("assets.cash", "Cash"),
            Self::ChannelClaims => ("assets.channel_claims", "Channel Claims"),
            Self::AssetClearing => ("assets.clearing", "Asset Clearing"),
            Self::InternalTransferClearing => (
                "assets.clearing.internal_transfer",
                "Internal Transfer Clearing",
            ),
            Self::ChannelCloseClearing => {
                ("assets.clearing.channel_close", "Unresolved Channel Close")
            }
        }
    }

    const fn id_number(self) -> u128 {
        match self {
            Self::Root => 0x0189_0be1_0000_7000_8000_0000_0000_0001,
            Self::OnChain => 0x0189_0be1_0000_7000_8000_0000_0000_0101,
            Self::Lightning => 0x0189_0be1_0000_7000_8000_0000_0000_0102,
            Self::Liquid => 0x0189_0be1_0000_7000_8000_0000_0000_0103,
            Self::ManagedCustody => 0x0189_0be1_0000_7000_8000_0000_0000_0104,
            Self::Cash => 0x0189_0be1_0000_7000_8000_0000_0000_0106,
            Self::ChannelClaims => 0x0189_0be1_0000_7000_8000_0000_0000_0105,
            Self::AssetClearing => 0x0189_0be1_0000_7000_8000_0000_0000_0110,
            Self::InternalTransferClearing => 0x0189_0be1_0000_7000_8000_0000_0000_0112,
            Self::ChannelCloseClearing => 0x0189_0be1_0000_7000_8000_0000_0000_0115,
        }
    }
}

impl LiabilityAccount {
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Root => ("liabilities", "Liabilities"),
            Self::CreditCards => ("liabilities.credit_cards", "Credit Cards"),
            Self::LiabilityClearing => ("liabilities.clearing", "Liability Clearing"),
            Self::CounterpartyClearing => {
                ("liabilities.clearing.counterparty", "Counterparty Clearing")
            }
            Self::OverpaymentClearing => {
                ("liabilities.clearing.overpayment", "Overpayment Clearing")
            }
        }
    }

    const fn id_number(self) -> u128 {
        match self {
            Self::Root => 0x0189_0be1_0000_7000_8000_0000_0000_0002,
            Self::CreditCards => 0x0189_0be1_0000_7000_8000_0000_0000_0124,
            Self::LiabilityClearing => 0x0189_0be1_0000_7000_8000_0000_0000_0120,
            Self::CounterpartyClearing => 0x0189_0be1_0000_7000_8000_0000_0000_0122,
            Self::OverpaymentClearing => 0x0189_0be1_0000_7000_8000_0000_0000_0123,
        }
    }
}

impl EquityAccount {
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Root => ("equity", "Equity"),
            Self::RetainedEarnings => ("equity.retained_earnings", "Retained Earnings"),
            Self::CurrencyTrading => ("equity.currency_trading", "Currency Trading"),
        }
    }

    const fn id_number(self) -> u128 {
        match self {
            Self::Root => 0x0189_0be1_0000_7000_8000_0000_0000_0003,
            Self::RetainedEarnings => 0x0189_0be1_0000_7000_8000_0000_0000_0201,
            Self::CurrencyTrading => 0x0189_0be1_0000_7000_8000_0000_0000_0202,
        }
    }
}

impl IncomeAccount {
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Root => ("income", "Income"),
            Self::RoutingIncome => ("income.routing", "Routing Income"),
            Self::PenaltyIncome => ("income.penalty", "Penalty Income"),
            Self::Tips => ("income.tips", "Tips"),
            Self::UncategorizedIncome => ("income.uncategorized", "Uncategorized Income"),
            Self::InterestIncome => ("income.interest", "Interest Income"),
            Self::MiningIncome => ("income.mining", "Mining Income"),
        }
    }

    const fn id_number(self) -> u128 {
        match self {
            Self::Root => 0x0189_0be1_0000_7000_8000_0000_0000_0004,
            Self::RoutingIncome => 0x0189_0be1_0000_7000_8000_0000_0000_0301,
            Self::PenaltyIncome => 0x0189_0be1_0000_7000_8000_0000_0000_0304,
            Self::Tips => 0x0189_0be1_0000_7000_8000_0000_0000_0303,
            Self::UncategorizedIncome => 0x0189_0be1_0000_7000_8000_0000_0000_0305,
            Self::InterestIncome => 0x0189_0be1_0000_7000_8000_0000_0000_0306,
            Self::MiningIncome => 0x0189_0be1_0000_7000_8000_0000_0000_0307,
        }
    }
}

impl ExpenseAccount {
    const fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Root => ("expenses", "Expenses"),
            Self::Fees => ("expenses.fees", "Fees"),
            Self::OnChainFees => ("expenses.fees.on_chain", "On-chain Fees"),
            Self::PenaltyFees => ("expenses.fees.on_chain.penalty", "Penalty Fees"),
            Self::ChannelCloseCosts => ("expenses.fees.channel_close", "Channel Close Costs"),
            Self::LightningFees => ("expenses.fees.lightning", "Lightning Fees"),
            Self::ManagedFees => ("expenses.fees.managed", "Managed Fees"),
            Self::LiquidFees => ("expenses.fees.liquid", "Liquid Fees"),
            Self::TradeFees => ("expenses.fees.trade", "Trade Fees"),
            Self::PegFees => ("expenses.fees.peg", "Peg Fees"),
            Self::LiquidityFees => ("expenses.fees.liquidity", "Liquidity Fees"),
            Self::Losses => ("expenses.losses", "Losses"),
            Self::BurnsAndLosses => ("expenses.losses.burns", "Burns and Losses"),
            Self::UncategorizedExpense => ("expenses.uncategorized", "Uncategorized Expense"),
        }
    }

    const fn id_number(self) -> u128 {
        match self {
            Self::Root => 0x0189_0be1_0000_7000_8000_0000_0000_0005,
            Self::Fees => 0x0189_0be1_0000_7000_8000_0000_0000_0401,
            Self::OnChainFees => 0x0189_0be1_0000_7000_8000_0000_0000_0402,
            Self::PenaltyFees => 0x0189_0be1_0000_7000_8000_0000_0000_0406,
            Self::ChannelCloseCosts => 0x0189_0be1_0000_7000_8000_0000_0000_0413,
            Self::LightningFees => 0x0189_0be1_0000_7000_8000_0000_0000_0403,
            Self::ManagedFees => 0x0189_0be1_0000_7000_8000_0000_0000_0404,
            Self::LiquidFees => 0x0189_0be1_0000_7000_8000_0000_0000_0405,
            Self::TradeFees => 0x0189_0be1_0000_7000_8000_0000_0000_0407,
            Self::PegFees => 0x0189_0be1_0000_7000_8000_0000_0000_0408,
            Self::LiquidityFees => 0x0189_0be1_0000_7000_8000_0000_0000_0409,
            Self::Losses => 0x0189_0be1_0000_7000_8000_0000_0000_0410,
            Self::BurnsAndLosses => 0x0189_0be1_0000_7000_8000_0000_0000_0411,
            Self::UncategorizedExpense => 0x0189_0be1_0000_7000_8000_0000_0000_0412,
        }
    }
}

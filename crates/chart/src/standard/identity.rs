#![doc = r" Identities, keys and labels of the standard accounts."]

use super::StandardAccount::{self, Asset, Equity, Expense, Income, Liability};
use super::accounts::{
    AssetAccount, EquityAccount, ExpenseAccount, IncomeAccount, LiabilityAccount,
};

impl StandardAccount {
    #[doc = r" Every account in version 1, in declaration order: the five roots, then each"]
    #[doc = r" family's remaining accounts."]
    pub const ALL: [Self; 45] = build_all();

    #[doc = r" Returns the stable machine-readable semantic key."]
    #[must_use]
    pub const fn key(self) -> &'static str {
        self.meta().0
    }

    #[doc = r" Returns the human-readable default label."]
    #[must_use]
    pub const fn label(self) -> &'static str {
        self.meta().1
    }

    pub(super) const fn id_value(self) -> u128 {
        ID_PREFIX | self.meta().2
    }

    const fn meta(self) -> (&'static str, &'static str, u128) {
        match self {
            Self::Asset(account) => account.meta(),
            Self::Liability(account) => account.meta(),
            Self::Equity(account) => account.meta(),
            Self::Income(account) => account.meta(),
            Self::Expense(account) => account.meta(),
        }
    }
}

const ID_PREFIX: u128 = 0x0189_0be1_0000_7000_8000_0000_0000_0000;

impl AssetAccount {
    const fn meta(self) -> (&'static str, &'static str, u128) {
        match self {
            Self::Root => ("assets", "Assets", 0x0001),
            Self::OnChain => ("assets.on_chain", "On-chain", 0x0101),
            Self::Lightning => ("assets.lightning", "Lightning", 0x0102),
            Self::Liquid => ("assets.liquid", "Liquid", 0x0103),
            Self::ManagedCustody => ("assets.managed_custody", "Managed Custody", 0x0104),
            Self::Cash => ("assets.cash", "Cash", 0x0106),
            Self::ChannelClaims => ("assets.channel_claims", "Channel Claims", 0x0105),
            Self::ThirdPartyCustody => {
                ("assets.third_party_custody", "Third-Party Custody", 0x0107)
            }
            Self::AssetClearing => ("assets.clearing", "Asset Clearing", 0x0110),
            Self::InternalTransferClearing => (
                "assets.clearing.internal_transfer",
                "Internal Transfer Clearing",
                0x0112,
            ),
            Self::ChannelCloseClearing => (
                "assets.clearing.channel_close",
                "Unresolved Channel Close",
                0x0115,
            ),
        }
    }
}

impl LiabilityAccount {
    const fn meta(self) -> (&'static str, &'static str, u128) {
        match self {
            Self::Root => ("liabilities", "Liabilities", 0x0002),
            Self::CreditCards => ("liabilities.credit_cards", "Credit Cards", 0x0124),
            Self::FundsHeldForOthers => (
                "liabilities.funds_held_for_others",
                "Funds Held for Others",
                0x0125,
            ),
            Self::LiabilityClearing => ("liabilities.clearing", "Liability Clearing", 0x0120),
            Self::CounterpartyClearing => (
                "liabilities.clearing.counterparty",
                "Counterparty Clearing",
                0x0122,
            ),
            Self::OverpaymentClearing => (
                "liabilities.clearing.overpayment",
                "Overpayment Clearing",
                0x0123,
            ),
        }
    }
}

impl EquityAccount {
    const fn meta(self) -> (&'static str, &'static str, u128) {
        match self {
            Self::Root => ("equity", "Equity", 0x0003),
            Self::RetainedEarnings => ("equity.retained_earnings", "Retained Earnings", 0x0201),
            Self::CurrencyTrading => ("equity.currency_trading", "Currency Trading", 0x0202),
            Self::OwnerCapital => ("equity.owner_capital", "Owner Capital", 0x0203),
            Self::OwnerDraws => ("equity.owner_draws", "Owner Draws", 0x0204),
        }
    }
}

impl IncomeAccount {
    const fn meta(self) -> (&'static str, &'static str, u128) {
        match self {
            Self::Root => ("income", "Income", 0x0004),
            Self::RoutingIncome => ("income.routing", "Routing Income", 0x0301),
            Self::PenaltyIncome => ("income.penalty", "Penalty Income", 0x0304),
            Self::Tips => ("income.tips", "Tips", 0x0303),
            Self::UncategorizedIncome => ("income.uncategorized", "Uncategorized Income", 0x0305),
            Self::InterestIncome => ("income.interest", "Interest Income", 0x0306),
            Self::MiningIncome => ("income.mining", "Mining Income", 0x0307),
            Self::SalesRevenue => ("income.sales", "Sales Revenue", 0x0308),
        }
    }
}

impl ExpenseAccount {
    const fn meta(self) -> (&'static str, &'static str, u128) {
        match self {
            Self::Root => ("expenses", "Expenses", 0x0005),
            Self::Fees => ("expenses.fees", "Fees", 0x0401),
            Self::OnChainFees => ("expenses.fees.on_chain", "On-chain Fees", 0x0402),
            Self::PenaltyFees => ("expenses.fees.on_chain.penalty", "Penalty Fees", 0x0406),
            Self::ChannelCloseCosts => {
                ("expenses.fees.channel_close", "Channel Close Costs", 0x0413)
            }
            Self::LightningFees => ("expenses.fees.lightning", "Lightning Fees", 0x0403),
            Self::ManagedFees => ("expenses.fees.managed", "Managed Fees", 0x0404),
            Self::LiquidFees => ("expenses.fees.liquid", "Liquid Fees", 0x0405),
            Self::TradeFees => ("expenses.fees.trade", "Trade Fees", 0x0407),
            Self::PegFees => ("expenses.fees.peg", "Peg Fees", 0x0408),
            Self::LiquidityFees => ("expenses.fees.liquidity", "Liquidity Fees", 0x0409),
            Self::Losses => ("expenses.losses", "Losses", 0x0410),
            Self::BurnsAndLosses => ("expenses.losses.burns", "Burns and Losses", 0x0411),
            Self::UncategorizedExpense => {
                ("expenses.uncategorized", "Uncategorized Expense", 0x0412)
            }
            Self::OperatingExpenses => ("expenses.operating", "Operating Expenses", 0x0414),
        }
    }
}

const ROOTS: [StandardAccount; 5] = [
    Asset(AssetAccount::Root),
    Liability(LiabilityAccount::Root),
    Equity(EquityAccount::Root),
    Income(IncomeAccount::Root),
    Expense(ExpenseAccount::Root),
];

const ASSET_ACCOUNTS: [StandardAccount; 10] = [
    Asset(AssetAccount::OnChain),
    Asset(AssetAccount::Lightning),
    Asset(AssetAccount::Liquid),
    Asset(AssetAccount::ManagedCustody),
    Asset(AssetAccount::Cash),
    Asset(AssetAccount::ChannelClaims),
    Asset(AssetAccount::ThirdPartyCustody),
    Asset(AssetAccount::AssetClearing),
    Asset(AssetAccount::InternalTransferClearing),
    Asset(AssetAccount::ChannelCloseClearing),
];

const LIABILITY_ACCOUNTS: [StandardAccount; 5] = [
    Liability(LiabilityAccount::CreditCards),
    Liability(LiabilityAccount::FundsHeldForOthers),
    Liability(LiabilityAccount::LiabilityClearing),
    Liability(LiabilityAccount::CounterpartyClearing),
    Liability(LiabilityAccount::OverpaymentClearing),
];

const EQUITY_ACCOUNTS: [StandardAccount; 4] = [
    Equity(EquityAccount::RetainedEarnings),
    Equity(EquityAccount::CurrencyTrading),
    Equity(EquityAccount::OwnerCapital),
    Equity(EquityAccount::OwnerDraws),
];

const INCOME_ACCOUNTS: [StandardAccount; 7] = [
    Income(IncomeAccount::RoutingIncome),
    Income(IncomeAccount::PenaltyIncome),
    Income(IncomeAccount::Tips),
    Income(IncomeAccount::UncategorizedIncome),
    Income(IncomeAccount::InterestIncome),
    Income(IncomeAccount::MiningIncome),
    Income(IncomeAccount::SalesRevenue),
];

const EXPENSE_ACCOUNTS: [StandardAccount; 14] = [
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
    Expense(ExpenseAccount::OperatingExpenses),
];

const fn build_all() -> [StandardAccount; 45] {
    let groups: [&[StandardAccount]; 6] = [
        &ROOTS,
        &ASSET_ACCOUNTS,
        &LIABILITY_ACCOUNTS,
        &EQUITY_ACCOUNTS,
        &INCOME_ACCOUNTS,
        &EXPENSE_ACCOUNTS,
    ];
    let mut out = [Asset(AssetAccount::Root); 45];
    let mut dest: &mut [StandardAccount] = &mut out;
    let mut group_tail: &[&[StandardAccount]] = &groups;
    while let Some((group, rest_groups)) = group_tail.split_first() {
        dest = copy_accounts(dest, group);
        group_tail = rest_groups;
    }
    out
}

const fn copy_accounts<'a>(
    dest: &'a mut [StandardAccount],
    mut src: &[StandardAccount],
) -> &'a mut [StandardAccount] {
    let Some((mut head, tail)) = dest.split_at_mut_checked(src.len()) else {
        return &mut [];
    };
    while let (Some((item, rest_src)), Some((slot, rest_head))) =
        (src.split_first(), head.split_first_mut())
    {
        *slot = *item;
        src = rest_src;
        head = rest_head;
    }
    tail
}

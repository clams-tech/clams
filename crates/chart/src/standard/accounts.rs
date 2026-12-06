#![doc = r" Standard accounts by kind and their parents."]

use super::StandardAccount;

#[doc = r" A standard account classified as an asset."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AssetAccount {
    #[doc = r" The asset root."]
    Root,
    #[doc = r" Bitcoin controlled on its base chain."]
    OnChain,
    #[doc = r" Bitcoin controlled through Lightning."]
    Lightning,
    #[doc = r" Assets controlled on Liquid."]
    Liquid,
    #[doc = r" Assets held by a managed custodian."]
    ManagedCustody,
    #[doc = r" Fiat balances held in deposit accounts at a bank or other managed provider."]
    Cash,
    #[doc = r" Claims arising from Lightning channel state."]
    ChannelClaims,
    #[doc = r" Assets held in temporary custody on behalf of third parties, excluded from owned inventory."]
    ThirdPartyCustody,
    #[doc = r" Parent for debit-normal technical clearing accounts."]
    AssetClearing,
    #[doc = r" Transfers between locations controlled by the entity."]
    InternalTransferClearing,
    #[doc = r" Historical channel-close amounts awaiting proven claim, fee or settlement classification."]
    ChannelCloseClearing,
}

impl AssetAccount {
    pub(super) const fn parent(self) -> Option<StandardAccount> {
        match self {
            Self::Root => None,
            Self::OnChain
            | Self::Lightning
            | Self::Liquid
            | Self::ManagedCustody
            | Self::Cash
            | Self::ChannelClaims
            | Self::ThirdPartyCustody
            | Self::AssetClearing => Some(StandardAccount::Asset(Self::Root)),
            Self::InternalTransferClearing | Self::ChannelCloseClearing => {
                Some(StandardAccount::Asset(Self::AssetClearing))
            }
        }
    }
}

#[doc = r" A standard account classified as a liability."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum LiabilityAccount {
    #[doc = r" The liability root."]
    Root,
    #[doc = r" Balances owed on credit cards and other managed credit accounts."]
    CreditCards,
    #[doc = r" Obligations for assets temporarily held in custody on behalf of third parties."]
    FundsHeldForOthers,
    #[doc = r" Parent for credit-normal technical clearing accounts."]
    LiabilityClearing,
    #[doc = r" Unclassified external counterlegs that are not specifically receipts or sends."]
    CounterpartyClearing,
    #[doc = r" Lightning receipts above the requested amount awaiting classification."]
    OverpaymentClearing,
}

impl LiabilityAccount {
    pub(super) const fn parent(self) -> Option<StandardAccount> {
        match self {
            Self::Root => None,
            Self::CreditCards | Self::FundsHeldForOthers | Self::LiabilityClearing => {
                Some(StandardAccount::Liability(Self::Root))
            }
            Self::CounterpartyClearing | Self::OverpaymentClearing => {
                Some(StandardAccount::Liability(Self::LiabilityClearing))
            }
        }
    }
}

#[doc = r" A standard account classified as equity."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EquityAccount {
    #[doc = r" The equity root."]
    Root,
    #[doc = r" Cumulative earnings retained by the entity."]
    RetainedEarnings,
    #[doc = r" Independently balanced native-unit counterlegs of multi-currency trades."]
    CurrencyTrading,
    #[doc = r" Equity contributed by the entity's owners."]
    OwnerCapital,
    #[doc = r" Equity distributed to or withdrawn by the entity's owners."]
    OwnerDraws,
}

impl EquityAccount {
    pub(super) const fn parent(self) -> Option<StandardAccount> {
        match self {
            Self::Root => None,
            Self::RetainedEarnings
            | Self::CurrencyTrading
            | Self::OwnerCapital
            | Self::OwnerDraws => Some(StandardAccount::Equity(Self::Root)),
        }
    }
}

#[doc = r" A standard account classified as income."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum IncomeAccount {
    #[doc = r" The income root."]
    Root,
    #[doc = r" Income earned by routing Lightning payments."]
    RoutingIncome,
    #[doc = r" Income earned from protocol or counterparty penalties."]
    PenaltyIncome,
    #[doc = r" Invoice excess classified as tip income by configured Clams policy."]
    Tips,
    #[doc = r" Income recognized without a more specific classification."]
    UncategorizedIncome,
    #[doc = r" Interest paid by a custodian or counterparty."]
    InterestIncome,
    #[doc = r" Block rewards and mining payouts."]
    MiningIncome,
    #[doc = r" Revenue earned from selling goods or services."]
    SalesRevenue,
}

impl IncomeAccount {
    pub(super) const fn parent(self) -> Option<StandardAccount> {
        match self {
            Self::Root => None,
            Self::RoutingIncome
            | Self::PenaltyIncome
            | Self::Tips
            | Self::UncategorizedIncome
            | Self::InterestIncome
            | Self::MiningIncome
            | Self::SalesRevenue => Some(StandardAccount::Income(Self::Root)),
        }
    }
}

#[doc = r" A standard account classified as an expense."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ExpenseAccount {
    #[doc = r" The expense root."]
    Root,
    #[doc = r" Parent for incurred fees."]
    Fees,
    #[doc = r" Fees incurred on the Bitcoin base chain."]
    OnChainFees,
    #[doc = r" Penalty fees incurred on the Bitcoin base chain."]
    PenaltyFees,
    #[doc = r" Channel value a close did not deliver on-chain to this side."]
    ChannelCloseCosts,
    #[doc = r" Fees incurred on Lightning."]
    LightningFees,
    #[doc = r" Fees charged by managed custodians."]
    ManagedFees,
    #[doc = r" Fees incurred on Liquid."]
    LiquidFees,
    #[doc = r" Fees incurred while executing trades."]
    TradeFees,
    #[doc = r" Fees incurred while pegging between Bitcoin and Liquid."]
    PegFees,
    #[doc = r" Recipient-side Lightning liquidity fees."]
    LiquidityFees,
    #[doc = r" Parent for recognized losses."]
    Losses,
    #[doc = r" Value proven to have been destroyed, burned, or lost as dust."]
    BurnsAndLosses,
    #[doc = r" Expenses recognized without a more specific classification."]
    UncategorizedExpense,
    #[doc = r" Ordinary expenses incurred while running the business."]
    OperatingExpenses,
}

impl ExpenseAccount {
    pub(super) const fn parent(self) -> Option<StandardAccount> {
        match self {
            Self::Root => None,
            Self::Fees | Self::Losses | Self::UncategorizedExpense | Self::OperatingExpenses => {
                Some(StandardAccount::Expense(Self::Root))
            }
            Self::OnChainFees
            | Self::LightningFees
            | Self::ManagedFees
            | Self::LiquidFees
            | Self::TradeFees
            | Self::PegFees
            | Self::LiquidityFees
            | Self::ChannelCloseCosts => Some(StandardAccount::Expense(Self::Fees)),
            Self::PenaltyFees => Some(StandardAccount::Expense(Self::OnChainFees)),
            Self::BurnsAndLosses => Some(StandardAccount::Expense(Self::Losses)),
        }
    }
}

impl From<AssetAccount> for StandardAccount {
    fn from(account: AssetAccount) -> Self {
        Self::Asset(account)
    }
}

impl From<LiabilityAccount> for StandardAccount {
    fn from(account: LiabilityAccount) -> Self {
        Self::Liability(account)
    }
}

impl From<EquityAccount> for StandardAccount {
    fn from(account: EquityAccount) -> Self {
        Self::Equity(account)
    }
}

impl From<IncomeAccount> for StandardAccount {
    fn from(account: IncomeAccount) -> Self {
        Self::Income(account)
    }
}

impl From<ExpenseAccount> for StandardAccount {
    fn from(account: ExpenseAccount) -> Self {
        Self::Expense(account)
    }
}

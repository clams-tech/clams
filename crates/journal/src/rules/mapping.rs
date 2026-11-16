#![doc = "Mapping from account roles to accounts."]
use super::{AccountId, AccountRole};
use crate::ManagedHolding;

#[doc = r" Optional account mappings supplied by one rule."]
#[doc = r""]
#[doc = r" Fields resolve independently, so setting one field does not erase a value"]
#[doc = r" supplied for another field by a less-specific rule."]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AccountMapping {
    #[doc = r" Mapping for on-chain wallet asset postings."]
    pub wallet_asset_account: Option<AccountId>,
    #[doc = r" Mapping for Lightning wallet asset postings."]
    pub lightning_asset_account: Option<AccountId>,
    #[doc = r" Mapping for managed-custody asset postings."]
    pub managed_asset_account: Option<AccountId>,
    #[doc = r" Mapping for managed deposit account postings."]
    pub managed_deposit_account: Option<AccountId>,
    #[doc = r" Mapping for managed credit account postings."]
    pub managed_credit_account: Option<AccountId>,
    #[doc = r" Mapping for Liquid wallet asset postings."]
    pub liquid_asset_account: Option<AccountId>,
    #[doc = r" Mapping for claims represented by Lightning channels."]
    pub channel_claim_account: Option<AccountId>,
    #[doc = r" Mapping for trade settlement clearing postings."]
    pub trade_clearing_account: Option<AccountId>,
    #[doc = r" Mapping for transfers between owned locations."]
    pub internal_transfer_account: Option<AccountId>,
    #[doc = r" Mapping for external counterlegs whose economic purpose is caller-classified."]
    pub counterparty_account: Option<AccountId>,
    #[doc = r" Mapping for fee postings."]
    pub fee_account: Option<AccountId>,
    #[doc = r" Mapping for recipient-side liquidity fees."]
    pub liquidity_fee_account: Option<AccountId>,
    #[doc = r" Mapping for on-chain mining fees paid from a non-chain wallet."]
    pub on_chain_fee_account: Option<AccountId>,
    #[doc = r" Mapping for invoice receipts above the requested amount, without presumed purpose."]
    pub overpayment_account: Option<AccountId>,
    #[doc = r" Mapping for opening pushes received from an external channel peer."]
    pub received_push_account: Option<AccountId>,
    #[doc = r" Mapping for provably destroyed value."]
    pub burn_account: Option<AccountId>,
    #[doc = r" Unresolved historical close counterlegs; never verified claim custody."]
    pub channel_close_clearing_account: Option<AccountId>,
}

impl AccountMapping {
    pub(super) const fn accounts(self) -> [(AccountRole, Option<AccountId>); 17] {
        [
            (AccountRole::WalletAsset, self.wallet_asset_account),
            (AccountRole::LightningAsset, self.lightning_asset_account),
            (
                AccountRole::Managed(ManagedHolding::Custody),
                self.managed_asset_account,
            ),
            (
                AccountRole::Managed(ManagedHolding::Deposit),
                self.managed_deposit_account,
            ),
            (
                AccountRole::Managed(ManagedHolding::Credit),
                self.managed_credit_account,
            ),
            (AccountRole::LiquidAsset, self.liquid_asset_account),
            (AccountRole::ChannelClaim, self.channel_claim_account),
            (AccountRole::TradeClearing, self.trade_clearing_account),
            (
                AccountRole::InternalTransfer,
                self.internal_transfer_account,
            ),
            (AccountRole::Counterparty, self.counterparty_account),
            (AccountRole::Fee, self.fee_account),
            (AccountRole::LiquidityFee, self.liquidity_fee_account),
            (AccountRole::OnChainFee, self.on_chain_fee_account),
            (AccountRole::Overpayment, self.overpayment_account),
            (AccountRole::ReceivedPush, self.received_push_account),
            (AccountRole::Burn, self.burn_account),
            (
                AccountRole::ChannelCloseClearing,
                self.channel_close_clearing_account,
            ),
        ]
    }

    pub(super) fn is_empty(self) -> bool {
        self.accounts().iter().all(|(_, account)| account.is_none())
    }

    pub(super) const fn account_for(self, role: AccountRole) -> Option<AccountId> {
        match role {
            AccountRole::WalletAsset => self.wallet_asset_account,
            AccountRole::LightningAsset => self.lightning_asset_account,
            AccountRole::Managed(holding) => self.managed_account(holding),
            AccountRole::LiquidAsset => self.liquid_asset_account,
            AccountRole::ChannelClaim => self.channel_claim_account,
            AccountRole::TradeClearing => self.trade_clearing_account,
            AccountRole::InternalTransfer => self.internal_transfer_account,
            AccountRole::Counterparty => self.counterparty_account,
            AccountRole::Fee => self.fee_account,
            AccountRole::LiquidityFee => self.liquidity_fee_account,
            AccountRole::OnChainFee => self.on_chain_fee_account,
            AccountRole::Overpayment => self.overpayment_account,
            AccountRole::ReceivedPush => self.received_push_account,
            AccountRole::Burn => self.burn_account,
            AccountRole::ChannelCloseClearing => self.channel_close_clearing_account,
        }
    }

    const fn managed_account(self, holding: ManagedHolding) -> Option<AccountId> {
        match holding {
            ManagedHolding::Custody => self.managed_asset_account,
            ManagedHolding::Deposit => self.managed_deposit_account,
            ManagedHolding::Credit => self.managed_credit_account,
        }
    }

    pub(super) fn referenced_accounts(self) -> impl Iterator<Item = AccountId> {
        self.accounts()
            .into_iter()
            .filter_map(|(_, account)| account)
    }
}

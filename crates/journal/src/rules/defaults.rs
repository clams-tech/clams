#![doc = "Per-family account defaults used to build default rules."]
use super::{AccountId, ConnectionId};

#[doc = r" Accounts used to materialize the standard mapping configuration."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BitcoinDefaults {
    #[doc = r" Caller-selected counterparty account for externally received value."]
    pub receive_counterparty: AccountId,
    #[doc = r" Caller-selected counterparty account for externally sent value."]
    pub send_counterparty: AccountId,
    #[doc = r" Caller-selected account for the counterleg of confirmed mining rewards."]
    pub mining_reward: AccountId,
    #[doc = r" Account for transaction fees."]
    pub fee: AccountId,
    #[doc = r" Clearing account for externally observed lines later proven to be owned transfers."]
    pub internal_transfer: AccountId,
    #[doc = r" Account for value proven to have been destroyed."]
    pub burn: AccountId,
}

#[doc = r" Accounts used to materialize standard Lightning mapping configuration."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LightningDefaults {
    #[doc = r" Caller-selected counterparty account for externally received payments."]
    pub receive_counterparty: AccountId,
    #[doc = r" Caller-selected counterparty account for externally sent payments."]
    pub send_counterparty: AccountId,
    #[doc = r" Account for incurred Lightning fees."]
    pub fee: AccountId,
    #[doc = r" Account for on-chain mining fees a Lightning wallet pays, such as a fee bump."]
    pub on_chain_fee: AccountId,
    #[doc = r" Counterparty account for earned routing fees."]
    pub routing_income: AccountId,
    #[doc = r" Caller-selected account for invoice receipts above the requested amount."]
    pub overpayment: AccountId,
    #[doc = r" Clearing account for transfers between owned Lightning locations."]
    pub internal_transfer: AccountId,
    #[doc = r" Expense account for recipient-side liquidity fees."]
    pub liquidity_fee: AccountId,
}

#[doc = r" Accounts used to materialize managed-custody mapping configuration."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedDefaults {
    #[doc = r" Caller-selected counterparty account for externally received value."]
    pub receive_counterparty: AccountId,
    #[doc = r" Caller-selected counterparty account for externally sent value."]
    pub send_counterparty: AccountId,
    #[doc = r" Income account for mining rewards credited to the managed account."]
    pub mining_income: AccountId,
    #[doc = r" Income account for interest credited to the managed account."]
    pub interest_income: AccountId,
    #[doc = r" Clearing account for transfers between owned locations."]
    pub internal_transfer: AccountId,
    #[doc = r" Account for incurred managed-service fees."]
    pub fee: AccountId,
}

#[doc = r" Accounts for the provider accounts a managed connection reports, such as bank and card accounts."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedAccountDefaults {
    #[doc = r" Asset account for balances held in managed deposit accounts."]
    pub deposit: AccountId,
    #[doc = r" Liability account for balances owed on managed credit accounts."]
    pub credit: AccountId,
}

#[doc = r" Accounts used to materialize exchange-fill mapping configuration."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TradeDefaults {
    #[doc = r" Per-asset clearing account used for independently balanced fill legs."]
    pub trade_clearing: AccountId,
    #[doc = r" Account for incurred exchange fees."]
    pub fee: AccountId,
}

#[doc = r" Accounts used to materialize Liquid wallet mapping configuration."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiquidDefaults {
    #[doc = r" Caller-selected counterparty account for externally received value."]
    pub receive_counterparty: AccountId,
    #[doc = r" Caller-selected counterparty account for externally sent value."]
    pub send_counterparty: AccountId,
    #[doc = r" Caller-selected counterparty account for issuance and reissuance value."]
    pub issuance_counterparty: AccountId,
    #[doc = r" Clearing account for transfers between owned locations."]
    pub internal_transfer: AccountId,
    #[doc = r" Account for incurred Liquid transaction fees."]
    pub fee: AccountId,
    #[doc = r" Account for value proven to have been destroyed."]
    pub burn: AccountId,
}

#[doc = r" Accounts used to materialize Lightning channel-lifecycle mappings."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelDefaults {
    #[doc = r" Signed technical clearing for source-evidenced unresolved channel closes."]
    pub close_clearing: AccountId,
    #[doc = r" Clearing account for the part of a shared-claim close output a peer funded."]
    pub counterparty_clearing: AccountId,
    #[doc = r" Account for opening pushes sent to an external channel peer."]
    pub sent_push: AccountId,
    #[doc = r" Income account for value recovered through a proven channel penalty."]
    pub penalty_income: AccountId,
    #[doc = r" Expense account for fees incurred by a proven channel penalty."]
    pub penalty_fee: AccountId,
    #[doc = r" Expense account for channel balance a peer took by penalizing a revoked"]
    #[doc = r" commitment this side published."]
    pub penalty_loss: AccountId,
    #[doc = r" Account for incurred on-chain channel transaction fees."]
    pub fee: AccountId,
    #[doc = r" Account for channel value a close did not deliver to this side, and for"]
    #[doc = r" the fees of HTLC resolutions, claim sweeps and anchor spends that follow it."]
    pub close_cost: AccountId,
    #[doc = r" Account for recipient-side channel liquidity fees."]
    pub liquidity_fee: AccountId,
    #[doc = r" Account for opening pushes received from an external channel peer."]
    pub received_push: AccountId,
    #[doc = r" Account for proven rounding or dust loss."]
    pub burn: AccountId,
}

#[doc = r" The asset account associated with a wallet connection."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalletAccounts {
    #[doc = r" Wallet connection being configured."]
    pub wallet: ConnectionId,
    #[doc = r" On-chain asset account holding this wallet's value."]
    pub wallet_asset_account: Option<AccountId>,
    #[doc = r" Lightning asset account holding this wallet's off-chain value."]
    pub lightning_asset_account: Option<AccountId>,
    #[doc = r" Managed-custody asset account holding this connection's value."]
    pub managed_asset_account: Option<AccountId>,
    #[doc = r" Liquid asset account holding this wallet's value."]
    pub liquid_asset_account: Option<AccountId>,
    #[doc = r" Channel-claim account associated with this connection."]
    pub channel_claim_account: Option<AccountId>,
}

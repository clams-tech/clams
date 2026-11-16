#![doc = "Validation of rule counts, wallet distinctness and known wallets."]
use super::{
    AccountId, AccountMapping, AccountRole, AccountRule, ActivityKind, BTreeSet, ConnectionId,
    MAX_WALLETS, RuleConfig, RulesError, WalletAccounts, WalletRule,
};
use crate::ManagedHolding;

pub(super) const fn validate_wallet_count(actual: usize) -> Result<(), RulesError> {
    if actual > MAX_WALLETS {
        Err(RulesError::TooManyWallets {
            actual,
            maximum: MAX_WALLETS,
        })
    } else {
        Ok(())
    }
}

pub(super) fn validate_distinct_wallets(wallets: &[WalletAccounts]) -> Result<(), RulesError> {
    let mut seen = BTreeSet::new();
    for wallet in wallets {
        if !seen.insert(wallet.wallet) {
            return Err(RulesError::DuplicateWallet {
                wallet: wallet.wallet,
            });
        }
    }
    Ok(())
}

pub(super) fn wallet_rules_for(
    wallets: &[WalletAccounts],
    role: AccountRole,
) -> Result<Vec<WalletRule>, RulesError> {
    wallets
        .iter()
        .map(|wallet| {
            let mut mapping = AccountMapping::default();
            let (account, destination) = match role {
                AccountRole::WalletAsset => (
                    wallet.wallet_asset_account,
                    &mut mapping.wallet_asset_account,
                ),
                AccountRole::LightningAsset => (
                    wallet.lightning_asset_account,
                    &mut mapping.lightning_asset_account,
                ),
                AccountRole::Managed(ManagedHolding::Custody) => (
                    wallet.managed_asset_account,
                    &mut mapping.managed_asset_account,
                ),
                AccountRole::LiquidAsset => (
                    wallet.liquid_asset_account,
                    &mut mapping.liquid_asset_account,
                ),
                AccountRole::ChannelClaim => (
                    wallet.channel_claim_account,
                    &mut mapping.channel_claim_account,
                ),
                AccountRole::Managed(ManagedHolding::Deposit | ManagedHolding::Credit)
                | AccountRole::ChannelCloseClearing
                | AccountRole::TradeClearing
                | AccountRole::InternalTransfer
                | AccountRole::Counterparty
                | AccountRole::Fee
                | AccountRole::LiquidityFee
                | AccountRole::OnChainFee
                | AccountRole::Overpayment
                | AccountRole::ReceivedPush
                | AccountRole::Burn => {
                    return Err(RulesError::MissingWalletAccount {
                        wallet: wallet.wallet,
                        role,
                    });
                }
            };
            let account = account.ok_or(RulesError::MissingWalletAccount {
                wallet: wallet.wallet,
                role,
            })?;
            *destination = Some(account);
            Ok(WalletRule {
                wallet: wallet.wallet,
                mapping,
            })
        })
        .collect()
}

pub(super) fn validate_known_wallets(
    config: &RuleConfig,
    known: &BTreeSet<ConnectionId>,
) -> Result<(), RulesError> {
    for &(activity, wallet) in config.rules.keys() {
        if let Some(wallet) = wallet
            && !known.contains(&wallet)
        {
            return Err(RulesError::RuleForUnknownWallet { activity, wallet });
        }
    }
    for &wallet in config.wallet_rules.keys() {
        if !known.contains(&wallet) {
            return Err(RulesError::WalletRuleForUnknownWallet { wallet });
        }
    }
    Ok(())
}

pub(super) fn validate_mapping(
    activity: ActivityKind,
    wallet: Option<ConnectionId>,
    mapping: &AccountMapping,
) -> Result<(), RulesError> {
    if mapping.is_empty() {
        return Err(RulesError::EmptyRule { activity, wallet });
    }
    for (role, account) in mapping.accounts() {
        if account.is_some() && !activity.supports_role(role) {
            return Err(inapplicable_role(activity, role));
        }
    }
    Ok(())
}

pub(super) const fn inapplicable_role(activity: ActivityKind, role: AccountRole) -> RulesError {
    match role {
        AccountRole::Counterparty => RulesError::CounterpartyNotApplicable { activity },
        AccountRole::Overpayment => RulesError::OverpaymentNotApplicable { activity },
        AccountRole::WalletAsset
        | AccountRole::LightningAsset
        | AccountRole::Managed(_)
        | AccountRole::LiquidAsset
        | AccountRole::ChannelClaim
        | AccountRole::ChannelCloseClearing
        | AccountRole::TradeClearing
        | AccountRole::InternalTransfer
        | AccountRole::Fee
        | AccountRole::LiquidityFee
        | AccountRole::OnChainFee
        | AccountRole::ReceivedPush
        | AccountRole::Burn => RulesError::RoleNotApplicable { activity, role },
    }
}

pub(super) fn global_rule(
    activity: ActivityKind,
    counterparty_account: Option<AccountId>,
    fee_account: Option<AccountId>,
    liquidity_fee_account: Option<AccountId>,
) -> AccountRule {
    AccountRule {
        activity,
        wallet: None,
        mapping: AccountMapping {
            counterparty_account,
            fee_account,
            liquidity_fee_account,
            ..AccountMapping::default()
        },
    }
}

pub(super) fn merge_disjoint_mappings(
    left: &AccountMapping,
    right: &AccountMapping,
) -> Result<AccountMapping, AccountRole> {
    for ((role, left_account), (_, right_account)) in
        left.accounts().into_iter().zip(right.accounts())
    {
        if left_account.is_some() && right_account.is_some() {
            return Err(role);
        }
    }
    Ok(AccountMapping {
        wallet_asset_account: left.wallet_asset_account.or(right.wallet_asset_account),
        lightning_asset_account: left
            .lightning_asset_account
            .or(right.lightning_asset_account),
        managed_asset_account: left.managed_asset_account.or(right.managed_asset_account),
        managed_deposit_account: left
            .managed_deposit_account
            .or(right.managed_deposit_account),
        managed_credit_account: left.managed_credit_account.or(right.managed_credit_account),
        liquid_asset_account: left.liquid_asset_account.or(right.liquid_asset_account),
        channel_claim_account: left.channel_claim_account.or(right.channel_claim_account),
        trade_clearing_account: left.trade_clearing_account.or(right.trade_clearing_account),
        internal_transfer_account: left
            .internal_transfer_account
            .or(right.internal_transfer_account),
        counterparty_account: left.counterparty_account.or(right.counterparty_account),
        fee_account: left.fee_account.or(right.fee_account),
        liquidity_fee_account: left.liquidity_fee_account.or(right.liquidity_fee_account),
        on_chain_fee_account: left.on_chain_fee_account.or(right.on_chain_fee_account),
        overpayment_account: left.overpayment_account.or(right.overpayment_account),
        received_push_account: left.received_push_account.or(right.received_push_account),
        burn_account: left.burn_account.or(right.burn_account),
        channel_close_clearing_account: left
            .channel_close_clearing_account
            .or(right.channel_close_clearing_account),
    })
}

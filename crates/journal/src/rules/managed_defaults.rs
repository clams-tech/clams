#![doc = "Default account rules for managed wallets and trades."]
use super::{
    AccountMapping, AccountRole, AccountRule, ActivityKind, ConnectionId, ManagedAccountDefaults,
    ManagedDefaults, RuleConfig, RulesError, TradeDefaults, WalletAccounts, WalletRule,
    global_rule, validate_distinct_wallets, validate_wallet_count, wallet_rules_for,
};
use crate::{ManagedActivityKind, ManagedHolding};

impl RuleConfig {
    #[doc = r" Builds managed-custody mappings without presuming income or expense."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for too many or duplicate wallets, or a wallet"]
    #[doc = r" without a managed asset account."]
    pub fn managed_defaults(
        defaults: ManagedDefaults,
        wallets: &[WalletAccounts],
    ) -> Result<Self, RulesError> {
        validate_wallet_count(wallets.len())?;
        validate_distinct_wallets(wallets)?;
        let mut rules = vec![
            global_rule(
                ActivityKind::Managed(ManagedActivityKind::Receive),
                Some(defaults.receive_counterparty),
                Some(defaults.fee),
                None,
            ),
            global_rule(
                ActivityKind::Managed(ManagedActivityKind::Send),
                Some(defaults.send_counterparty),
                Some(defaults.fee),
                None,
            ),
            AccountRule {
                activity: ActivityKind::Managed(ManagedActivityKind::Transfer),
                wallet: None,
                mapping: AccountMapping {
                    internal_transfer_account: Some(defaults.internal_transfer),
                    fee_account: Some(defaults.fee),
                    ..AccountMapping::default()
                },
            },
            global_rule(
                ActivityKind::Managed(ManagedActivityKind::MiningPayout),
                Some(defaults.mining_income),
                Some(defaults.fee),
                None,
            ),
            global_rule(
                ActivityKind::Managed(ManagedActivityKind::InterestPayout),
                Some(defaults.interest_income),
                Some(defaults.fee),
                None,
            ),
        ];
        for rule in &mut rules {
            rule.mapping.internal_transfer_account = Some(defaults.internal_transfer);
        }
        Self::try_new_complete(
            rules,
            wallet_rules_for(wallets, AccountRole::Managed(ManagedHolding::Custody))?,
            Vec::new(),
        )
    }

    #[doc = r" Builds wallet-wide mappings for the deposit and credit accounts of managed `wallets`."]
    #[doc = r""]
    #[doc = r" Combine it with [`RuleConfig::managed_defaults`] for connections whose provider"]
    #[doc = r" reports individual accounts; each account stays an instrument on the posting."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for too many or duplicate wallets."]
    pub fn managed_account_defaults(
        defaults: ManagedAccountDefaults,
        wallets: &[ConnectionId],
    ) -> Result<Self, RulesError> {
        validate_wallet_count(wallets.len())?;
        let wallet_rules = wallets
            .iter()
            .map(|&wallet| WalletRule {
                wallet,
                mapping: AccountMapping {
                    managed_deposit_account: Some(defaults.deposit),
                    managed_credit_account: Some(defaults.credit),
                    ..AccountMapping::default()
                },
            })
            .collect();
        Self::try_new_complete(Vec::new(), wallet_rules, Vec::new())
    }

    #[doc = r" Builds exchange-fill mappings that balance every asset independently."]
    #[doc = r""]
    #[doc = r" The supplied account IDs are not looked up here; callers retain the"]
    #[doc = r" chart-existence and category validation contract."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] only if the generated selector is invalid."]
    pub fn trade_defaults(defaults: TradeDefaults) -> Result<Self, RulesError> {
        Self::try_new(vec![AccountRule {
            activity: ActivityKind::Trade,
            wallet: None,
            mapping: AccountMapping {
                trade_clearing_account: Some(defaults.trade_clearing),
                fee_account: Some(defaults.fee),
                ..AccountMapping::default()
            },
        }])
    }
}

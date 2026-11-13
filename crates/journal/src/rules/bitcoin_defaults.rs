#![doc = "Default account rules for Bitcoin wallets."]
use super::{
    AccountRole, ActivityKind, BitcoinDefaults, RuleConfig, RulesError, WalletAccounts,
    global_rule, validate_distinct_wallets, validate_wallet_count, wallet_rules_for,
};
use crate::BitcoinActivityKind;

impl RuleConfig {
    #[doc = r" Builds standard rules using the same records accepted from users."]
    #[doc = r""]
    #[doc = r" External receipts and payments map to caller-selected counterparty"]
    #[doc = r" accounts, while confirmed mining rewards use their own caller-selected"]
    #[doc = r" account. Fees use the supplied fee account, and each wallet contributes"]
    #[doc = r" one compact wallet-wide on-chain asset mapping. This constructor does not"]
    #[doc = r" classify a receipt as income or a payment as expense."]
    #[doc = r" The caller remains responsible for account existence and categories."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for too many or duplicate wallets."]
    pub fn defaults(
        defaults: BitcoinDefaults,
        wallets: &[WalletAccounts],
    ) -> Result<Self, RulesError> {
        validate_wallet_count(wallets.len())?;
        validate_distinct_wallets(wallets)?;

        let mut rules = Vec::with_capacity(5);
        rules.extend([
            global_rule(
                ActivityKind::Bitcoin(BitcoinActivityKind::Receive),
                Some(defaults.receive_counterparty),
                Some(defaults.fee),
                None,
            ),
            global_rule(
                ActivityKind::Bitcoin(BitcoinActivityKind::Send),
                Some(defaults.send_counterparty),
                Some(defaults.fee),
                None,
            ),
            global_rule(
                ActivityKind::Bitcoin(BitcoinActivityKind::Transfer),
                None,
                Some(defaults.fee),
                None,
            ),
            global_rule(
                ActivityKind::Bitcoin(BitcoinActivityKind::Consolidation),
                None,
                Some(defaults.fee),
                None,
            ),
            global_rule(
                ActivityKind::Bitcoin(BitcoinActivityKind::Mining),
                Some(defaults.mining_reward),
                Some(defaults.fee),
                None,
            ),
        ]);
        for rule in &mut rules {
            rule.mapping.internal_transfer_account = Some(defaults.internal_transfer);
            rule.mapping.burn_account = Some(defaults.burn);
        }
        let wallet_rules = wallet_rules_for(wallets, AccountRole::WalletAsset)?;
        Self::try_new_complete(rules, wallet_rules, Vec::new())
    }
}

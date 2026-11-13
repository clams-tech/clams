#![doc = "Default account rules for Liquid wallets."]
use super::{
    AccountMapping, AccountRole, AccountRule, ActivityKind, LiquidDefaults, RuleConfig, RulesError,
    WalletAccounts, validate_distinct_wallets, validate_wallet_count, wallet_rules_for,
};
use crate::LiquidActivityKind;

impl RuleConfig {
    #[doc = r" Builds Liquid wallet mappings without presuming income or expense."]
    #[doc = r""]
    #[doc = r" Ordinary receipts and issuance or reissuance use independently supplied"]
    #[doc = r" counterparty accounts."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for too many or duplicate wallets, or a wallet"]
    #[doc = r" without a Liquid asset account."]
    pub fn liquid_defaults(
        defaults: LiquidDefaults,
        wallets: &[WalletAccounts],
    ) -> Result<Self, RulesError> {
        validate_wallet_count(wallets.len())?;
        validate_distinct_wallets(wallets)?;
        let external = [
            (
                ActivityKind::Liquid(LiquidActivityKind::Receive),
                defaults.receive_counterparty,
            ),
            (
                ActivityKind::Liquid(LiquidActivityKind::Send),
                defaults.send_counterparty,
            ),
            (
                ActivityKind::Liquid(LiquidActivityKind::Issuance),
                defaults.issuance_counterparty,
            ),
        ]
        .map(|(activity, counterparty)| AccountRule {
            activity,
            wallet: None,
            mapping: AccountMapping {
                counterparty_account: Some(counterparty),
                internal_transfer_account: Some(defaults.internal_transfer),
                fee_account: Some(defaults.fee),
                burn_account: Some(defaults.burn),
                ..AccountMapping::default()
            },
        });
        let internal = [
            ActivityKind::Liquid(LiquidActivityKind::Transfer),
            ActivityKind::Liquid(LiquidActivityKind::Consolidation),
        ]
        .map(|activity| AccountRule {
            activity,
            wallet: None,
            mapping: AccountMapping {
                internal_transfer_account: Some(defaults.internal_transfer),
                fee_account: Some(defaults.fee),
                burn_account: Some(defaults.burn),
                ..AccountMapping::default()
            },
        });
        Self::try_new_complete(
            external.into_iter().chain(internal).collect(),
            wallet_rules_for(wallets, AccountRole::LiquidAsset)?,
            Vec::new(),
        )
    }
}

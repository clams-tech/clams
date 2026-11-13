#![doc = "Default account rules for Lightning and channel activity."]
use super::{
    AccountMapping, AccountRole, AccountRule, ActivityKind, ChannelDefaults, LightningDefaults,
    RuleConfig, RulesError, WalletAccounts, global_rule, validate_distinct_wallets,
    validate_wallet_count, wallet_rules_for,
};
use crate::{ChannelActivityKind, LightningActivityKind};

impl RuleConfig {
    #[doc = r" Builds standard Lightning rules using ordinary configuration records."]
    #[doc = r""]
    #[doc = r" External receipts, payments, and overpayments map to caller-selected"]
    #[doc = r" accounts. Routing income remains an explicit classification. Owned"]
    #[doc = r" transfers and recipient-side liquidity fees have distinct roles, and"]
    #[doc = r" each wallet contributes one wallet-wide Lightning asset mapping. This"]
    #[doc = r" constructor does not infer income, expense, or tip classifications from"]
    #[doc = r" payment direction or overpayment."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for too many or duplicate wallets."]
    pub fn lightning_defaults(
        defaults: LightningDefaults,
        wallets: &[WalletAccounts],
    ) -> Result<Self, RulesError> {
        validate_wallet_count(wallets.len())?;
        validate_distinct_wallets(wallets)?;

        let mut rules = Vec::with_capacity(5);
        rules.extend([
            AccountRule {
                activity: ActivityKind::Lightning(LightningActivityKind::Receive),
                wallet: None,
                mapping: AccountMapping {
                    counterparty_account: Some(defaults.receive_counterparty),
                    fee_account: Some(defaults.fee),
                    liquidity_fee_account: Some(defaults.liquidity_fee),
                    overpayment_account: Some(defaults.overpayment),
                    ..AccountMapping::default()
                },
            },
            global_rule(
                ActivityKind::Lightning(LightningActivityKind::Send),
                Some(defaults.send_counterparty),
                Some(defaults.fee),
                Some(defaults.liquidity_fee),
            ),
            global_rule(
                ActivityKind::Lightning(LightningActivityKind::Transfer),
                None,
                Some(defaults.fee),
                Some(defaults.liquidity_fee),
            ),
            global_rule(
                ActivityKind::Lightning(LightningActivityKind::Rebalance),
                None,
                Some(defaults.fee),
                Some(defaults.liquidity_fee),
            ),
            AccountRule {
                activity: ActivityKind::Lightning(LightningActivityKind::Forward),
                wallet: None,
                mapping: AccountMapping {
                    counterparty_account: Some(defaults.routing_income),
                    fee_account: Some(defaults.fee),
                    internal_transfer_account: Some(defaults.internal_transfer),
                    ..AccountMapping::default()
                },
            },
        ]);
        for rule in &mut rules {
            rule.mapping.internal_transfer_account = Some(defaults.internal_transfer);
            if matches!(
                rule.activity,
                ActivityKind::Lightning(
                    LightningActivityKind::Send | LightningActivityKind::Receive
                )
            ) {
                rule.mapping.on_chain_fee_account = Some(defaults.on_chain_fee);
            }
        }
        let wallet_rules = wallet_rules_for(wallets, AccountRole::LightningAsset)?;
        Self::try_new_complete(rules, wallet_rules, Vec::new())
    }

    #[doc = r" Builds channel-lifecycle mappings and compact per-connection claim accounts."]
    #[doc = r""]
    #[doc = r" On-chain and Lightning asset locations remain supplied by the Bitcoin"]
    #[doc = r" and Lightning wallet mappings, because a channel plan can reference"]
    #[doc = r" different connections for those locations. Proven penalty proceeds,"]
    #[doc = r" penalty fees and balance lost to a peer's penalty map independently; close"]
    #[doc = r" fees and undelivered close value map to the close-cost account; other"]
    #[doc = r" channel fees use the ordinary fee account."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for too many or duplicate wallets, or a supplied"]
    #[doc = r" channel connection without a claim account."]
    pub fn channel_defaults(
        defaults: ChannelDefaults,
        channel_wallets: &[WalletAccounts],
    ) -> Result<Self, RulesError> {
        validate_wallet_count(channel_wallets.len())?;
        validate_distinct_wallets(channel_wallets)?;
        let fee_rule = |(activity, fee)| AccountRule {
            activity: ActivityKind::Channel(activity),
            wallet: None,
            mapping: AccountMapping {
                fee_account: Some(fee),
                ..AccountMapping::default()
            },
        };
        let mut rules = [
            (ChannelActivityKind::Open, defaults.fee),
            (ChannelActivityKind::Splice, defaults.fee),
            (ChannelActivityKind::HtlcResolution, defaults.close_cost),
            (ChannelActivityKind::Sweep, defaults.close_cost),
            (ChannelActivityKind::Anchor, defaults.close_cost),
        ]
        .map(fee_rule)
        .into_iter()
        .collect::<Vec<_>>();
        rules.extend([
            AccountRule {
                activity: ActivityKind::Channel(ChannelActivityKind::Close),
                wallet: None,
                mapping: AccountMapping {
                    counterparty_account: Some(defaults.counterparty_clearing),
                    fee_account: Some(defaults.close_cost),
                    ..AccountMapping::default()
                },
            },
            AccountRule {
                activity: ActivityKind::Channel(ChannelActivityKind::Push),
                wallet: None,
                mapping: AccountMapping {
                    counterparty_account: Some(defaults.sent_push),
                    liquidity_fee_account: Some(defaults.liquidity_fee),
                    received_push_account: Some(defaults.received_push),
                    ..AccountMapping::default()
                },
            },
            AccountRule {
                activity: ActivityKind::Channel(ChannelActivityKind::Penalty),
                wallet: None,
                mapping: AccountMapping {
                    counterparty_account: Some(defaults.penalty_income),
                    fee_account: Some(defaults.penalty_fee),
                    ..AccountMapping::default()
                },
            },
            AccountRule {
                activity: ActivityKind::Channel(ChannelActivityKind::PenaltyLoss),
                wallet: None,
                mapping: AccountMapping {
                    counterparty_account: Some(defaults.penalty_loss),
                    ..AccountMapping::default()
                },
            },
            AccountRule {
                activity: ActivityKind::Channel(ChannelActivityKind::Rounding),
                wallet: None,
                mapping: AccountMapping {
                    fee_account: Some(defaults.fee),
                    burn_account: Some(defaults.burn),
                    ..AccountMapping::default()
                },
            },
        ]);
        for rule in &mut rules {
            rule.mapping.channel_close_clearing_account = Some(defaults.close_clearing);
        }
        Self::try_new_complete(
            rules,
            wallet_rules_for(channel_wallets, AccountRole::ChannelClaim)?,
            Vec::new(),
        )
    }
}

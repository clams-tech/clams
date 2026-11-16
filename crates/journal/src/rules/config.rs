#![doc = "Account rule configuration and overrides."]
use super::{
    AccountMapping, ActivityKind, BTreeMap, ConnectionId, JournalId, LineId, MAX_OVERRIDES,
    MAX_RULES, MAX_WALLET_RULES, RulesError, validate_mapping,
};

#[doc = r" An account correction for one stable journal or one line within it."]
#[doc = r""]
#[doc = r" The override can only select accounts for roles already present in the"]
#[doc = r" interpreted plan. It cannot change a posting's side, amount, asset, wallet,"]
#[doc = r" fee identity, or journal and line IDs."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountOverride {
    #[doc = r" Stable identity of the journal being corrected."]
    pub journal_id: JournalId,
    #[doc = r" Stable line identity, or `None` to apply to every matching role in the journal."]
    pub line_id: Option<LineId>,
    #[doc = r" Role-specific account choices supplied by this override."]
    pub mapping: AccountMapping,
}

#[doc = r" A validated version 1 collection of account selectors."]
#[doc = r""]
#[doc = r" Version 1 TOML containing only activity rules remains readable. Configuration"]
#[doc = r" order has no semantic meaning. Each selector may occur at most once."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleConfig {
    pub(super) rules: BTreeMap<(ActivityKind, Option<ConnectionId>), AccountMapping>,
    pub(super) wallet_rules: BTreeMap<ConnectionId, AccountMapping>,
    pub(super) overrides: BTreeMap<JournalId, JournalOverrides>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct JournalOverrides {
    pub(super) journal: Option<AccountMapping>,
    pub(super) lines: BTreeMap<LineId, AccountMapping>,
}

impl RuleConfig {
    #[doc = r" Validates a collection of rules."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for excessive, duplicate, empty, or structurally"]
    #[doc = r" invalid rules."]
    pub fn try_new(rules: Vec<AccountRule>) -> Result<Self, RulesError> {
        Self::try_new_complete(rules, Vec::new(), Vec::new())
    }

    #[doc = r" Validates activity rules and stable journal or line overrides."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for excessive, duplicate, empty, or structurally"]
    #[doc = r" invalid records."]
    pub fn try_new_with_overrides(
        rules: Vec<AccountRule>,
        overrides: Vec<AccountOverride>,
    ) -> Result<Self, RulesError> {
        Self::try_new_complete(rules, Vec::new(), overrides)
    }

    #[doc = r" Validates every supported account selector in one configuration layer."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for excessive, duplicate, empty, or structurally"]
    #[doc = r" invalid records."]
    pub fn try_new_complete(
        rules: Vec<AccountRule>,
        wallet_rules: Vec<WalletRule>,
        overrides: Vec<AccountOverride>,
    ) -> Result<Self, RulesError> {
        if rules.len() > MAX_RULES {
            return Err(RulesError::TooManyRules {
                actual: rules.len(),
                maximum: MAX_RULES,
            });
        }
        if wallet_rules.len() > MAX_WALLET_RULES {
            return Err(RulesError::TooManyWalletRules {
                actual: wallet_rules.len(),
                maximum: MAX_WALLET_RULES,
            });
        }
        if overrides.len() > MAX_OVERRIDES {
            return Err(RulesError::TooManyOverrides {
                actual: overrides.len(),
                maximum: MAX_OVERRIDES,
            });
        }

        let mut validated_rules = BTreeMap::new();
        for rule in rules {
            validate_mapping(rule.activity, rule.wallet, &rule.mapping)?;
            if validated_rules
                .insert((rule.activity, rule.wallet), rule.mapping)
                .is_some()
            {
                return Err(RulesError::DuplicateRule {
                    activity: rule.activity,
                    wallet: rule.wallet,
                });
            }
        }

        let mut validated_wallet_rules = BTreeMap::new();
        for rule in wallet_rules {
            if rule.mapping.is_empty() {
                return Err(RulesError::EmptyWalletRule {
                    wallet: rule.wallet,
                });
            }
            if validated_wallet_rules
                .insert(rule.wallet, rule.mapping)
                .is_some()
            {
                return Err(RulesError::DuplicateWalletRule {
                    wallet: rule.wallet,
                });
            }
        }

        let mut validated_overrides = BTreeMap::<JournalId, JournalOverrides>::new();
        for account_override in overrides {
            if account_override.mapping.is_empty() {
                return Err(RulesError::EmptyOverride {
                    journal_id: account_override.journal_id,
                    line_id: account_override.line_id,
                });
            }
            let journal_overrides = validated_overrides
                .entry(account_override.journal_id.clone())
                .or_default();
            let previous = match &account_override.line_id {
                Some(line_id) => journal_overrides
                    .lines
                    .insert(line_id.clone(), account_override.mapping),
                None => journal_overrides.journal.replace(account_override.mapping),
            };
            if previous.is_some() {
                return Err(RulesError::DuplicateOverride {
                    journal_id: account_override.journal_id,
                    line_id: account_override.line_id,
                });
            }
        }

        Ok(Self {
            rules: validated_rules,
            wallet_rules: validated_wallet_rules,
            overrides: validated_overrides,
        })
    }
}

impl RuleConfig {
    #[doc = r" Keeps the activity-wide rules and the rules of `wallets`, dropping those of every other"]
    #[doc = r" wallet, so a configuration written for many wallets fits a narrower known-wallet scope."]
    #[must_use]
    pub fn for_wallets(&self, wallets: &[ConnectionId]) -> Self {
        let keeps = |wallet: &ConnectionId| wallets.contains(wallet);
        Self {
            rules: self
                .rules
                .iter()
                .filter(|((_, wallet), _)| wallet.as_ref().is_none_or(keeps))
                .map(|(key, mapping)| (*key, *mapping))
                .collect(),
            wallet_rules: self
                .wallet_rules
                .iter()
                .filter(|(wallet, _)| keeps(wallet))
                .map(|(wallet, mapping)| (*wallet, *mapping))
                .collect(),
            overrides: self.overrides.clone(),
        }
    }
}

#[doc = r" Account mappings selected by activity and, optionally, wallet."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountRule {
    #[doc = r" Activity to which the rule applies."]
    pub activity: ActivityKind,
    #[doc = r" Wallet selector, or `None` for an activity-wide rule."]
    pub wallet: Option<ConnectionId>,
    #[doc = r" Account fields supplied by this rule."]
    pub mapping: AccountMapping,
}

#[doc = r" Wallet-wide account mappings used when no activity selector supplies a role."]
#[doc = r""]
#[doc = r" A single record can distinguish on-chain, Lightning, managed, and Liquid"]
#[doc = r" locations for a connection without multiplying the record by every activity."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalletRule {
    #[doc = r" Wallet connection to which this mapping applies."]
    pub wallet: ConnectionId,
    #[doc = r" Role-specific accounts supplied for this wallet."]
    pub mapping: AccountMapping,
}

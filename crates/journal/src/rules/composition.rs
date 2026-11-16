#![doc = "Combination of rule configurations and listing of referenced accounts."]
use super::{
    AccountId, AccountMapping, AccountOverride, AccountRule, BTreeMap, BTreeSet, JournalId, LineId,
    MAX_OVERRIDES, MAX_RULES, RuleConfig, RulesError, WalletRule, merge_disjoint_mappings,
};

impl RuleConfig {
    #[doc = r" Combines configurations into one rule layer."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] when the cumulative rule count exceeds"]
    #[doc = r" [`MAX_RULES`] or when configurations contain the same selector."]
    pub fn combine(configs: &[Self]) -> Result<Self, RulesError> {
        let mut rule_count = 0_usize;
        let mut override_count = 0_usize;
        for config in configs {
            rule_count = rule_count.saturating_add(config.rules.len());
            if rule_count > MAX_RULES {
                return Err(RulesError::TooManyRules {
                    actual: rule_count,
                    maximum: MAX_RULES,
                });
            }
            let config_override_count: usize = config
                .overrides
                .values()
                .map(|overrides| {
                    usize::from(overrides.journal.is_some()).saturating_add(overrides.lines.len())
                })
                .sum();
            override_count = override_count.saturating_add(config_override_count);
            if override_count > MAX_OVERRIDES {
                return Err(RulesError::TooManyOverrides {
                    actual: override_count,
                    maximum: MAX_OVERRIDES,
                });
            }
        }

        let mut rules = Vec::with_capacity(rule_count);
        let mut seen_rule_selectors = BTreeSet::new();
        let mut wallet_rules = BTreeMap::new();
        let mut overrides = Vec::with_capacity(override_count);
        for config in configs {
            for &(activity, wallet) in config.rules.keys() {
                if !seen_rule_selectors.insert((activity, wallet)) {
                    return Err(RulesError::DuplicateRule { activity, wallet });
                }
            }
            rules.extend(
                config
                    .rules
                    .iter()
                    .map(|(&(activity, wallet), &mapping)| AccountRule {
                        activity,
                        wallet,
                        mapping,
                    }),
            );
            for (&wallet, &mapping) in &config.wallet_rules {
                match wallet_rules.get(&wallet).copied() {
                    None => {
                        wallet_rules.insert(wallet, mapping);
                    }
                    Some(existing) => {
                        let merged = merge_disjoint_mappings(&existing, &mapping)
                            .map_err(|role| RulesError::DuplicateWalletRole { wallet, role })?;
                        wallet_rules.insert(wallet, merged);
                    }
                }
            }
            overrides.extend(
                config
                    .override_mappings()
                    .map(|(journal_id, line_id, mapping)| AccountOverride {
                        journal_id: journal_id.clone(),
                        line_id: line_id.cloned(),
                        mapping,
                    }),
            );
        }
        Self::try_new_complete(
            rules,
            wallet_rules
                .into_iter()
                .map(|(wallet, mapping)| WalletRule { wallet, mapping })
                .collect(),
            overrides,
        )
    }

    #[doc = r" Returns every unique account referenced by this configuration."]
    #[doc = r""]
    #[doc = r" The result includes activity rules, wallet-wide rules, and journal or"]
    #[doc = r" line overrides in ascending [`AccountId`] order. It does not validate"]
    #[doc = r" account existence or account categories. For `r` account references"]
    #[doc = r" and `a` unique accounts, this takes `O(r log a)` time and `O(a)` space."]
    #[must_use]
    pub fn referenced_accounts(&self) -> BTreeSet<AccountId> {
        self.rules
            .values()
            .chain(self.wallet_rules.values())
            .copied()
            .chain(self.override_mappings().map(|(_, _, mapping)| mapping))
            .flat_map(AccountMapping::referenced_accounts)
            .collect()
    }

    pub(super) fn override_mappings(
        &self,
    ) -> impl Iterator<Item = (&JournalId, Option<&LineId>, AccountMapping)> {
        self.overrides.iter().flat_map(|(journal_id, overrides)| {
            overrides
                .journal
                .into_iter()
                .map(move |mapping| (journal_id, None, mapping))
                .chain(
                    overrides
                        .lines
                        .iter()
                        .map(move |(line_id, &mapping)| (journal_id, Some(line_id), mapping)),
                )
        })
    }
}

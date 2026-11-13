#![doc = "Resolution of an account for a role, with the source of the decision."]
use super::{
    AccountId, AccountRole, ActivityKind, BTreeSet, ConnectionId, JournalId, LineId, MappingLayer,
    RuleConfig, RulesError, inapplicable_role, resolve_layer, resolve_override_layer,
    validate_known_wallets, validate_wallet_count,
};

#[doc = r" Origin of an account selected during rule resolution."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappingSource {
    #[doc = r" The account came from a user's override for one journal line."]
    LineOverride,
    #[doc = r" The account came from a user's override for a whole journal."]
    JournalOverride,
    #[doc = r" The account came from the materialized default configuration."]
    BuiltInDefault,
    #[doc = r" The account came from a user's activity-wide rule."]
    GlobalRule,
    #[doc = r" The account came from a user's wallet-specific rule."]
    WalletRule,
    #[doc = r" The account came from a user's wallet-wide role mapping."]
    WalletWideRule,
}

impl MappingSource {
    #[doc = r" Returns the stable lowercase name of the mapping source."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LineOverride => "line override",
            Self::JournalOverride => "journal override",
            Self::BuiltInDefault => "built-in default",
            Self::GlobalRule => "global rule",
            Self::WalletRule => "wallet rule",
            Self::WalletWideRule => "wallet-wide rule",
        }
    }
}

#[doc = r" An account selected for one posting role."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountDecision {
    #[doc = r" Selected ledger account."]
    pub account_id: AccountId,
    #[doc = r" Configuration layer that supplied the account."]
    pub source: MappingSource,
    #[doc = r" Wallet selector that matched, or `None` for an activity-wide rule."]
    pub matched_wallet: Option<ConnectionId>,
}

#[doc = r" Validated default and user account mapping layers."]
#[derive(Debug, Clone)]
pub struct AccountRules {
    pub(super) defaults: RuleConfig,
    pub(super) user: RuleConfig,
    pub(super) known_wallets: BTreeSet<ConnectionId>,
}

impl AccountRules {
    #[doc = r" Validates default and user configurations against known wallets."]
    #[doc = r""]
    #[doc = r" The same selector may occur in both layers because user rules override"]
    #[doc = r" defaults. Wallet selectors in either layer must refer to `known_wallets`."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for too many or duplicate known wallets, or a rule"]
    #[doc = r" that refers to an unknown wallet."]
    pub fn try_new(
        defaults: RuleConfig,
        user: RuleConfig,
        known_wallets: &[ConnectionId],
    ) -> Result<Self, RulesError> {
        validate_wallet_count(known_wallets.len())?;
        let mut known = BTreeSet::new();
        for &wallet in known_wallets {
            if !known.insert(wallet) {
                return Err(RulesError::DuplicateKnownWallet { wallet });
            }
        }
        validate_known_wallets(&defaults, &known)?;
        validate_known_wallets(&user, &known)?;
        Ok(Self {
            defaults,
            user,
            known_wallets: known,
        })
    }

    #[doc = r" Returns whether this connection belongs to the caller's accounting wallet scope."]
    #[must_use]
    pub fn is_known_wallet(&self, wallet: ConnectionId) -> bool {
        self.known_wallets.contains(&wallet)
    }

    #[doc = r" Returns every unique account referenced by the default and user layers."]
    #[doc = r""]
    #[doc = r" The result includes activity rules, wallet-wide rules, and journal or"]
    #[doc = r" line overrides in ascending [`AccountId`] order. It does not validate"]
    #[doc = r" account existence or account categories. For `r` account references"]
    #[doc = r" and `a` unique accounts, this takes `O(r log a)` time and `O(a)` space."]
    #[must_use]
    pub fn referenced_accounts(&self) -> BTreeSet<AccountId> {
        self.defaults
            .referenced_accounts()
            .into_iter()
            .chain(self.user.referenced_accounts())
            .collect()
    }

    #[doc = r" Resolves without journal context, so stable overrides cannot apply."]
    #[doc = r""]
    #[doc = r" User activity-and-wallet, user activity-wide, and user wallet-wide"]
    #[doc = r" selectors precede the corresponding default layer. Thus a user global"]
    #[doc = r" activity rule also precedes a default wallet-wide mapping. Each account"]
    #[doc = r" role resolves independently from the other mapping fields."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for an unknown wallet, an inapplicable"]
    #[doc = r" counterparty role, or an incomplete pair of configurations."]
    pub fn resolve(
        &self,
        activity: ActivityKind,
        wallet: ConnectionId,
        role: AccountRole,
    ) -> Result<AccountDecision, RulesError> {
        self.validate_resolution(activity, wallet, role)?;
        self.resolve_without_override(activity, wallet, role)
    }

    #[doc = r" Resolves an account with stable journal and line override context."]
    #[doc = r""]
    #[doc = r" Precedence is user line override, user journal override, ordinary user"]
    #[doc = r" selectors, default line override, default journal override, then"]
    #[doc = r" ordinary default selectors. A line override affects only its exact"]
    #[doc = r" journal-and-line pair, allowing different outputs in one batched event"]
    #[doc = r" to receive different classifications."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`RulesError`] for an unknown wallet, a role that does not apply"]
    #[doc = r" to the activity, or a missing mapping."]
    pub fn resolve_for(
        &self,
        journal_id: &JournalId,
        line_id: &LineId,
        activity: ActivityKind,
        wallet: ConnectionId,
        role: AccountRole,
    ) -> Result<AccountDecision, RulesError> {
        self.validate_resolution(activity, wallet, role)?;
        if let Some(decision) =
            resolve_override_layer(&self.user, journal_id, line_id, role, MappingLayer::User)
        {
            return Ok(decision);
        }
        if let Some(decision) =
            resolve_layer(&self.user, activity, wallet, role, MappingLayer::User)
        {
            return Ok(decision);
        }
        if let Some(decision) = resolve_override_layer(
            &self.defaults,
            journal_id,
            line_id,
            role,
            MappingLayer::Default,
        ) {
            return Ok(decision);
        }
        if let Some(decision) = resolve_layer(
            &self.defaults,
            activity,
            wallet,
            role,
            MappingLayer::Default,
        ) {
            return Ok(decision);
        }
        Err(RulesError::MissingMapping {
            activity,
            wallet,
            role,
        })
    }

    pub(super) fn validate_resolution(
        &self,
        activity: ActivityKind,
        wallet: ConnectionId,
        role: AccountRole,
    ) -> Result<(), RulesError> {
        if !self.known_wallets.contains(&wallet) {
            return Err(RulesError::UnknownWallet { wallet });
        }
        if !activity.supports_role(role) {
            return Err(inapplicable_role(activity, role));
        }
        Ok(())
    }

    pub(super) fn resolve_without_override(
        &self,
        activity: ActivityKind,
        wallet: ConnectionId,
        role: AccountRole,
    ) -> Result<AccountDecision, RulesError> {
        if let Some(decision) =
            resolve_layer(&self.user, activity, wallet, role, MappingLayer::User)
        {
            return Ok(decision);
        }
        if let Some(decision) = resolve_layer(
            &self.defaults,
            activity,
            wallet,
            role,
            MappingLayer::Default,
        ) {
            return Ok(decision);
        }
        Err(RulesError::MissingMapping {
            activity,
            wallet,
            role,
        })
    }
}

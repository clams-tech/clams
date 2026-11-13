#![doc = "Layered resolution of rule and override mappings."]
use super::{
    AccountDecision, AccountRole, ActivityKind, ConnectionId, JournalId, LineId, MappingSource,
    RuleConfig,
};

pub(super) fn resolve_layer(
    config: &RuleConfig,
    activity: ActivityKind,
    wallet: ConnectionId,
    role: AccountRole,
    layer: MappingLayer,
) -> Option<AccountDecision> {
    if let Some(account_id) = config
        .rules
        .get(&(activity, Some(wallet)))
        .copied()
        .and_then(|mapping| mapping.account_for(role))
    {
        return Some(AccountDecision {
            account_id,
            source: match layer {
                MappingLayer::Default => MappingSource::BuiltInDefault,
                MappingLayer::User => MappingSource::WalletRule,
            },
            matched_wallet: Some(wallet),
        });
    }
    if let Some(account_id) = config
        .rules
        .get(&(activity, None))
        .copied()
        .and_then(|mapping| mapping.account_for(role))
    {
        return Some(AccountDecision {
            account_id,
            source: match layer {
                MappingLayer::Default => MappingSource::BuiltInDefault,
                MappingLayer::User => MappingSource::GlobalRule,
            },
            matched_wallet: None,
        });
    }
    config
        .wallet_rules
        .get(&wallet)
        .copied()
        .and_then(|mapping| mapping.account_for(role))
        .map(|account_id| AccountDecision {
            account_id,
            source: match layer {
                MappingLayer::Default => MappingSource::BuiltInDefault,
                MappingLayer::User => MappingSource::WalletWideRule,
            },
            matched_wallet: Some(wallet),
        })
}

pub(super) fn resolve_override_layer(
    config: &RuleConfig,
    journal_id: &JournalId,
    line_id: &LineId,
    role: AccountRole,
    layer: MappingLayer,
) -> Option<AccountDecision> {
    if config.overrides.is_empty() {
        return None;
    }
    let overrides = config.overrides.get(journal_id)?;
    if let Some(account_id) = overrides
        .lines
        .get(line_id)
        .copied()
        .and_then(|mapping| mapping.account_for(role))
    {
        return Some(AccountDecision {
            account_id,
            source: match layer {
                MappingLayer::Default => MappingSource::BuiltInDefault,
                MappingLayer::User => MappingSource::LineOverride,
            },
            matched_wallet: None,
        });
    }
    overrides
        .journal
        .and_then(|mapping| mapping.account_for(role))
        .map(|account_id| AccountDecision {
            account_id,
            source: match layer {
                MappingLayer::Default => MappingSource::BuiltInDefault,
                MappingLayer::User => MappingSource::JournalOverride,
            },
            matched_wallet: None,
        })
}

#[derive(Debug, Clone, Copy)]
pub(super) enum MappingLayer {
    Default,
    User,
}

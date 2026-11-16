#![doc = "Pure application-composition layer that binds source evidence, explicit economic choices and chart-backed journal rules into journals, lot events and archive inputs, without storage, network access, authentication or rates policy. Report projection lives in `clams-reports` and durable processing in `clams-engine`. Source origins keep the caller-asserted network, and Testnet and Testnet4 never share a namespace."]
pub mod bitcoin;
mod channel_close;
pub mod closing;
mod composition;
pub mod custom;
pub mod funding;
pub mod lightning_capital;
pub mod lightning_profitability;
pub mod node_wallet;
pub mod node_wallet_claims;
pub mod node_wallet_core_ln;
pub mod node_wallet_funding;
pub mod node_wallet_lnd;
pub mod phoenix;
mod prepared;
pub mod river;
pub mod transaction;

pub use channel_close::CloseAudit;
pub use composition::{
    AccountReferenceError, MissingStandardAccountError, StandardAccountDefinitionError,
    StandardRuleConnections, StandardRulesError, build_standard_bitcoin_rules,
    build_standard_channel_rules, build_standard_lightning_rules, build_standard_liquid_rules,
    build_standard_managed_balance_rules, build_standard_managed_trade_rules, build_standard_rules,
    validate_account_references,
};
pub use prepared::Disposition;

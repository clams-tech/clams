#![doc = r" Deterministic account mapping for journal posting intents."]
#![doc = r""]
#![doc = r" Default and user configuration are validated typed rule sets; this module performs no file access."]

use crate::{AccountRole, ActivityKind};
use clams_ledger::{AccountId, ConnectionId, JournalId, LineId};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;


mod config;
pub use config::AccountOverride;
pub use config::AccountRule;
pub use config::RuleConfig;
pub use config::WalletRule;

mod bitcoin_defaults;

mod layers;
use layers::MappingLayer;
use layers::resolve_layer;
use layers::resolve_override_layer;

mod validation;
use validation::global_rule;
use validation::inapplicable_role;
use validation::merge_disjoint_mappings;
use validation::validate_distinct_wallets;
use validation::validate_known_wallets;
use validation::validate_mapping;
use validation::validate_wallet_count;
use validation::wallet_rules_for;

mod bridge_defaults;

mod composition;

mod lightning_defaults;

mod managed_defaults;

mod resolution;
pub use resolution::AccountDecision;
pub use resolution::AccountRules;
pub use resolution::MappingSource;

mod bounds;
pub use bounds::MAX_OVERRIDES;
pub use bounds::MAX_RULES;
pub use bounds::MAX_WALLET_RULES;
pub use bounds::MAX_WALLETS;

mod defaults;
pub use defaults::BitcoinDefaults;
pub use defaults::ChannelDefaults;
pub use defaults::LightningDefaults;
pub use defaults::LiquidDefaults;
pub use defaults::ManagedAccountDefaults;
pub use defaults::ManagedDefaults;
pub use defaults::TradeDefaults;
pub use defaults::WalletAccounts;

mod mapping;
pub use mapping::AccountMapping;

mod errors;
pub use errors::RulesError;

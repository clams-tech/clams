#![doc = "Non-secret scan scope summaries (branches, index ranges and stopping rules) for wallet connections."]

use clams_engine::EngineRead;
use clams_engine::api::{
    ConnectionState, PageLimit,
    catalogue::{ConnectionSettings, WalletDiscoveryPolicy, WalletDiscoveryTarget},
};
use clams_ledger::ConnectionId;
use serde_json::{Value, json};

use crate::storage::CliResult;

#[doc = "Non-secret summary of what addresses or derivation branches a connection scans."]
pub(crate) struct ConnectionScanScope {
    pub connection_id: ConnectionId,
    pub label: String,
    pub scope: Value,
    pub summary: String,
    pub bounded: bool,
}

#[doc = "Returns the non-secret scan scope JSON and one-line summary for an on-chain wallet connection."]
pub(crate) fn for_settings(settings: &ConnectionSettings) -> Option<(Value, String, bool)> {
    match settings {
        ConnectionSettings::BitcoinAddress(value) => {
            let count = value.addresses.len();
            let noun = if count == 1 { "address" } else { "addresses" };
            let summary = format!(
                "{count} fixed {noun} (fixed_addresses; funds on other wallet addresses are not scanned)"
            );
            let scope = json!({
                "kind": "fixed_addresses",
                "address_count": count,
                "stopping_rule": "fixed_addresses",
                "bounded": true,
            });
            Some((scope, summary, true))
        }
        ConnectionSettings::BitcoinDescriptor(value) => {
            let targets: Vec<&WalletDiscoveryTarget> =
                value.definitions.iter().map(|def| &def.target).collect();
            Some(targets_scope("bitcoin_descriptor", &targets))
        }
        ConnectionSettings::BitcoinXpub(value) => {
            let mut branches = Vec::with_capacity(value.definitions.len());
            let mut bounded = false;
            for (index, def) in value.definitions.iter().enumerate() {
                let (rule, gap_limit) = policy_fields(def.target.policy);
                if gap_limit.is_none() {
                    bounded = true;
                }
                branches.push(json!({
                    "definition": index,
                    "suffix": def.suffix,
                    "script_type": def.script_type.as_str(),
                    "start": def.target.start,
                    "end_exclusive": def.target.end,
                    "stopping_rule": rule,
                    "gap_limit": gap_limit,
                }));
            }
            let summary = format_ranges(
                value.definitions.len(),
                value
                    .definitions
                    .iter()
                    .map(|def| (def.target.start, def.target.end, def.target.policy)),
                bounded,
            );
            let scope = json!({
                "kind": "bitcoin_xpub",
                "definition_count": value.definitions.len(),
                "branches": branches,
                "bounded": bounded,
            });
            Some((scope, summary, bounded))
        }
        ConnectionSettings::LiquidDescriptor(value) => {
            let mut branches = Vec::with_capacity(value.members.len());
            let mut bounded = false;
            for (index, member) in value.members.iter().enumerate() {
                let (rule, gap_limit) = policy_fields(member.policy);
                if gap_limit.is_none() {
                    bounded = true;
                }
                branches.push(json!({
                    "member": index,
                    "start": member.start,
                    "end_exclusive": member.end_exclusive,
                    "stopping_rule": rule,
                    "gap_limit": gap_limit,
                }));
            }
            let summary = format_ranges(
                value.members.len(),
                value
                    .members
                    .iter()
                    .map(|m| (m.start, m.end_exclusive, m.policy)),
                bounded,
            );
            let scope = json!({
                "kind": "liquid_descriptor",
                "member_count": value.members.len(),
                "branches": branches,
                "bounded": bounded,
            });
            Some((scope, summary, bounded))
        }
        ConnectionSettings::CoreLn(_)
        | ConnectionSettings::Lnd(_)
        | ConnectionSettings::Nwc(_)
        | ConnectionSettings::Phoenixd(_)
        | ConnectionSettings::Custom(_)
        | ConnectionSettings::Plugin(_)
        | _ => None,
    }
}

#[doc = "Collects non-secret scan scopes for active wallet connections belonging to any network in `networks`."]
pub(crate) fn for_networks(
    read: &EngineRead<'_>,
    networks: &[String],
) -> CliResult<Vec<ConnectionScanScope>> {
    let mut scopes = Vec::new();
    let mut cursor = None;
    loop {
        let page = read.connection_descriptors(cursor.as_ref(), PageLimit::default())?;
        for descriptor in page.items {
            if descriptor.connection.state != ConnectionState::Active {
                continue;
            }
            let Some(config) = descriptor.configuration.as_ref() else {
                continue;
            };
            let Some(settings) = config.configuration.settings.as_ref() else {
                continue;
            };
            let mut matched = false;
            for network in networks {
                if matches_network(read, descriptor.connection.id, settings, network)? {
                    matched = true;
                    break;
                }
            }
            if !matched {
                continue;
            }
            if let Some((scope, summary, bounded)) = for_settings(settings) {
                scopes.push(ConnectionScanScope {
                    connection_id: descriptor.connection.id,
                    label: config.configuration.label.clone(),
                    scope,
                    summary,
                    bounded,
                });
            }
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    Ok(scopes)
}

fn matches_network(
    read: &EngineRead<'_>,
    id: ConnectionId,
    settings: &ConnectionSettings,
    target_network: &str,
) -> CliResult<bool> {
    match settings {
        ConnectionSettings::BitcoinAddress(v) => Ok(v.network.to_string() == target_network),
        ConnectionSettings::BitcoinDescriptor(v) => Ok(v.network.to_string() == target_network),
        ConnectionSettings::BitcoinXpub(v) => Ok(v.network.to_string() == target_network),
        ConnectionSettings::LiquidDescriptor(_) => matches_liquid_network(read, id, target_network),
        ConnectionSettings::CoreLn(_)
        | ConnectionSettings::Lnd(_)
        | ConnectionSettings::Nwc(_)
        | ConnectionSettings::Phoenixd(_)
        | ConnectionSettings::Custom(_)
        | ConnectionSettings::Plugin(_)
        | _ => Ok(false),
    }
}

fn matches_liquid_network(
    read: &EngineRead<'_>,
    id: ConnectionId,
    target_network: &str,
) -> CliResult<bool> {
    let Some(genesis) = read.liquid_genesis(id)? else {
        return Ok(false);
    };
    let genesis_hex = genesis.to_string();
    let named = clams_engine::api::catalogue::liquid_network_name(&genesis_hex);
    let prefixed = format!("liquid:{genesis_hex}");
    Ok(genesis_hex == target_network || named == target_network || prefixed == target_network)
}

fn targets_scope(kind: &'static str, targets: &[&WalletDiscoveryTarget]) -> (Value, String, bool) {
    let mut branches = Vec::with_capacity(targets.len());
    let mut bounded = false;
    for (index, target) in targets.iter().enumerate() {
        let (rule, gap_limit) = policy_fields(target.policy);
        if gap_limit.is_none() {
            bounded = true;
        }
        branches.push(json!({
            "definition": index,
            "start": target.start,
            "end_exclusive": target.end,
            "stopping_rule": rule,
            "gap_limit": gap_limit,
        }));
    }
    let summary = format_ranges(
        targets.len(),
        targets.iter().map(|t| (t.start, t.end, t.policy)),
        bounded,
    );
    let scope = json!({
        "kind": kind,
        "definition_count": targets.len(),
        "branches": branches,
        "bounded": bounded,
    });
    (scope, summary, bounded)
}

fn policy_fields(policy: WalletDiscoveryPolicy) -> (&'static str, Option<u32>) {
    match policy {
        WalletDiscoveryPolicy::GapLimited { gap_limit } => ("gap_limit", Some(gap_limit)),
        WalletDiscoveryPolicy::Finite | _ => ("finite", None),
    }
}

fn format_ranges(
    count: usize,
    mut ranges: impl Iterator<Item = (u32, u32, WalletDiscoveryPolicy)>,
    bounded: bool,
) -> String {
    let noun = if count == 1 { "branch" } else { "branches" };
    let Some(first) = ranges.next() else {
        return format!("{count} {noun}");
    };
    let all_same = ranges.all(|item| item == first);
    if all_same {
        match first.2 {
            WalletDiscoveryPolicy::GapLimited { gap_limit } => format!(
                "{count} {noun}, indexes {}..{} (gap limit {gap_limit})",
                first.0, first.1
            ),
            WalletDiscoveryPolicy::Finite | _ => format!(
                "{count} {noun}, finite range {}..{} (indexes >= {} are not scanned)",
                first.0, first.1, first.1
            ),
        }
    } else if bounded {
        format!("{count} {noun} (mixed ranges, includes finite bounds)")
    } else {
        format!("{count} {noun} (mixed gap-limited ranges)")
    }
}

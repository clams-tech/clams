#![doc = "Reads exported Liquid watch-only members into the normal atomic registration path."]

use clams_engine::api::catalogue::{
    LiquidDescriptorConnectionConfiguration, LiquidDescriptorMember, MAX_CONNECTION_SETTINGS_BYTES,
    MAX_LIQUID_DESCRIPTOR_MEMBERS, OnchainChain, WalletDiscoveryPolicy,
};
use clams_engine::connections::inspect_liquid_descriptor;
use clams_engine::{Engine, connections::ConnectionSetup};
use serde_json::{Value, json};
use std::fmt::Write as _;

use crate::{
    args::connection::add::liquid::MemberArgs, connection::config_file, storage::CliResult,
};

const DEFAULT_GAP: u32 = 20;
const UNHARDENED_END: u32 = 1 << 31;

pub(super) fn setup(engine: &Engine, args: MemberArgs) -> CliResult<ConnectionSetup> {
    let mut members = Vec::new();
    let mut total_branches = 0_usize;
    for path in args.descriptor_file {
        let export = config_file::read_text(
            &path,
            "Liquid descriptor export",
            MAX_CONNECTION_SETTINGS_BYTES,
        )?;
        let mut lines = export
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .peekable();
        if lines.peek().is_none() {
            return Err(
                "empty Liquid descriptor export; supply one watch-only descriptor per line".into(),
            );
        }
        for line in lines {
            let shape = inspect_liquid_descriptor(line)?;
            total_branches = total_branches.saturating_add(shape.branches);
            if total_branches > MAX_LIQUID_DESCRIPTOR_MEMBERS {
                return Err(format!(
                    "too many Liquid descriptor members; supply up to {MAX_LIQUID_DESCRIPTOR_MEMBERS} expanded branches across all files"
                )
                .into());
            }
            let gap = args
                .gap_limit
                .or((shape.ranged && args.end_exclusive.is_none()).then_some(DEFAULT_GAP));
            let policy = gap.map_or(WalletDiscoveryPolicy::Finite, |gap_limit| {
                WalletDiscoveryPolicy::GapLimited { gap_limit }
            });
            let end_exclusive =
                args.end_exclusive
                    .unwrap_or(if shape.ranged { UNHARDENED_END } else { 1 });
            members.push(LiquidDescriptorMember {
                descriptor: line.to_owned(),
                start: args.start.unwrap_or(0),
                end_exclusive,
                policy,
            });
        }
    }
    let source_id = config_file::source_flag(engine, args.source.as_deref(), OnchainChain::Liquid)?;
    Ok(ConnectionSetup::LiquidDescriptor(
        LiquidDescriptorConnectionConfiguration {
            policy_asset: args
                .policy_asset
                .as_deref()
                .map(str::parse)
                .transpose()
                .map_err(crate::failure::context(
                    "invalid --policy-asset; supply the network's 64-digit hexadecimal asset ID",
                ))?,
            source_id,
            members,
        },
    ))
}

pub(super) fn describe(
    settings: &LiquidDescriptorConnectionConfiguration,
    message: &mut String,
) -> CliResult<Value> {
    writeln!(message, "\nLiquid source: {}", settings.source_id)?;
    let mut members = Vec::new();
    for (index, member) in settings.members.iter().enumerate() {
        if let WalletDiscoveryPolicy::GapLimited { gap_limit } = member.policy {
            writeln!(
                message,
                "Member {index}: indexes {}..{} (gap limit {gap_limit})",
                member.start, member.end_exclusive
            )?;
            members.push(json!({
                "start": member.start,
                "end_exclusive": member.end_exclusive,
                "gap_limit": gap_limit,
            }));
        } else {
            writeln!(
                message,
                "Member {index}: indexes {}..{} (exclusive end)",
                member.start, member.end_exclusive
            )?;
            members.push(json!({
                "start": member.start,
                "end_exclusive": member.end_exclusive,
            }));
        }
    }
    Ok(json!({"source_id": settings.source_id.to_string(), "members": members}))
}

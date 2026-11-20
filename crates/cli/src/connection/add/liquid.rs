#![doc = "Reads exported Liquid watch-only members into the normal atomic registration path."]

use clams_engine::{LocalEngine, connections::ConnectionSetup};
use clams_storage_sqlite::api::catalogue::{
    LiquidDescriptorConnectionConfiguration, LiquidDescriptorMember, MAX_CONNECTION_SETTINGS_BYTES,
    MAX_LIQUID_DESCRIPTOR_MEMBERS, OnchainChain,
};
use serde_json::{Value, json};
use std::fmt::Write as _;

use crate::{
    args::connection::add::liquid::MemberArgs, connection::config_file, storage::CliResult,
};

pub(super) fn setup(engine: &LocalEngine, args: MemberArgs) -> CliResult<ConnectionSetup> {
    let end_exclusive = args
        .end_exclusive
        .ok_or("pass --end-exclusive with --descriptor-file")?;
    let mut members = Vec::new();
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
            if members.len() >= MAX_LIQUID_DESCRIPTOR_MEMBERS {
                return Err(format!("too many Liquid descriptor members; supply up to {MAX_LIQUID_DESCRIPTOR_MEMBERS} across all files").into());
            }
            members.push(LiquidDescriptorMember {
                descriptor: line.to_owned(),
                start: args.start.unwrap_or(0),
                end_exclusive,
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
        writeln!(
            message,
            "Member {index}: indexes {}..{} (exclusive end)",
            member.start, member.end_exclusive
        )?;
        members.push(json!({"start":member.start,"end_exclusive":member.end_exclusive}));
    }
    Ok(json!({"source_id":settings.source_id.to_string(),"members":members}))
}
